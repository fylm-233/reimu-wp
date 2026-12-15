//! Local index. Loading this module never stats or opens an audio source.
use crate::backend::Track;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};
// Keep explicit matches with the track, independent of the metadata-keyed auto cache.
pub(crate) mod matched_lyrics {
    use reimuplayer::music::lyrics::{LyricKind, LyricLine, Lyrics};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Match {
        word_by_word: bool,
        original: Vec<(u64, String)>,
        translation: Vec<(u64, String)>,
        roman: Vec<(u64, String)>,
        offset_ms: i64,
        dropped_lines: usize,
    }
    pub fn serialize<S: Serializer>(
        value: &Option<Lyrics>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let lines = |v: &[LyricLine]| v.iter().map(|l| (l.start_ms, l.text.clone())).collect();
        value
            .as_ref()
            .map(|l| Match {
                word_by_word: l.kind == LyricKind::WordByWord,
                original: lines(&l.lines),
                translation: lines(&l.translation),
                roman: lines(&l.roman),
                offset_ms: l.offset_ms,
                dropped_lines: l.dropped_lines,
            })
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Lyrics>, D::Error> {
        let lines = |v: Vec<(u64, String)>| {
            v.into_iter()
                .map(|(start_ms, text)| LyricLine { start_ms, text })
                .collect()
        };
        Ok(Option::<Match>::deserialize(deserializer)?.map(|m| Lyrics {
            kind: if m.word_by_word {
                LyricKind::WordByWord
            } else {
                LyricKind::Plain
            },
            lines: lines(m.original),
            translation: lines(m.translation),
            roman: lines(m.roman),
            offset_ms: m.offset_ms,
            dropped_lines: m.dropped_lines,
        }))
    }
}

pub fn location() -> PathBuf {
    let filename = if std::env::args().any(|a| a == "--test-window") {
        let key = std::env::var("REIMU_TEST_LIBRARY")
            .ok()
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .unwrap_or_else(|| std::process::id().to_string());
        format!("test-library-{key}.json")
    } else {
        "library.json".into()
    };
    crate::app_paths::data_dir().join(filename)
}
pub struct Index {
    conn: Connection,
}
pub fn path_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        let clean = if let Some(p) = raw.strip_prefix("\\\\?\\UNC\\") {
            format!("\\\\{p}")
        } else {
            raw.strip_prefix("\\\\?\\").unwrap_or(&raw).to_string()
        };
        clean.replace('/', "\\").to_lowercase()
    }
    #[cfg(not(windows))]
    raw.into_owned()
}
impl Index {
    pub fn open(path: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(path.parent().ok_or("曲库索引路径无效")?)
            .map_err(|e| e.to_string())?;
        let conn = Connection::open(path.with_extension("sqlite3")).map_err(|e| e.to_string())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-2048; CREATE TABLE IF NOT EXISTS tracks(path TEXT PRIMARY KEY,payload TEXT NOT NULL,fingerprint TEXT); CREATE TABLE IF NOT EXISTS roots(path TEXT PRIMARY KEY,status TEXT NOT NULL DEFAULT '待检查'); CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY,value TEXT);").map_err(|e|e.to_string())?;
        let mut index = Self { conn };
        let migrated: bool = index
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM meta WHERE key='migrated')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !migrated {
            if path.exists() {
                let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                let mut tracks: Vec<Track> =
                    serde_json::from_slice(&bytes).map_err(|e| format!("迁移原曲库失败：{e}"))?;
                for t in &mut tracks {
                    if let Some(uri) = t.remote_cover.as_ref().filter(|s| s.starts_with("data:")) {
                        use base64::Engine;
                        t.remote_cover = uri
                            .split_once(',')
                            .and_then(|(_, b)| {
                                base64::engine::general_purpose::STANDARD.decode(b).ok()
                            })
                            .and_then(|b| crate::cover_cache::image_uri(&b));
                    }
                }
                index.save(&tracks)?;
                let mut parents = std::collections::HashSet::new();
                for t in tracks.iter().filter(|t| t.online_id.is_none()) {
                    if let Some(parent) = t.path.parent() {
                        if parents.insert(path_key(parent)) {
                            index.register_root(parent)?;
                        }
                    }
                }
            }
            index
                .conn
                .execute("INSERT OR REPLACE INTO meta VALUES('migrated','1')", [])
                .map_err(|e| e.to_string())?;
        }
        Ok(index)
    }
    pub fn all(&self) -> Result<Vec<Track>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT payload FROM tracks ORDER BY rowid")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            r.map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        })
        .collect()
    }
    pub fn under(&self, root: &Path) -> Result<Vec<Track>, String> {
        let mut prefix = path_key(root);
        if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
            prefix.push(std::path::MAIN_SEPARATOR);
        }
        let upper = format!("{prefix}\u{10ffff}");
        let mut stmt = self
            .conn
            .prepare("SELECT payload FROM tracks WHERE path>=?1 AND path<?2")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![prefix, upper], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        rows.map(|r| {
            r.map_err(|e| e.to_string())
                .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        })
        .collect()
    }
    pub fn cached(&self, path: &Path, fingerprint: &str) -> Result<Option<Track>, String> {
        let result: Option<String> = self
            .conn
            .query_row(
                "SELECT payload FROM tracks WHERE path=?1 AND fingerprint=?2",
                params![path_key(path), fingerprint],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(result
            .and_then(|s| serde_json::from_str::<Track>(&s).ok())
            .filter(|t| {
                t.remote_cover
                    .as_ref()
                    .is_none_or(|u| crate::cover_cache::valid_uri(u))
            }))
    }
    pub fn save(&mut self, tracks: &[Track]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt=tx.prepare_cached("INSERT INTO tracks(path,payload) VALUES(?1,?2) ON CONFLICT(path) DO UPDATE SET payload=excluded.payload WHERE payload!=excluded.payload").map_err(|e|e.to_string())?;
            for t in tracks.iter().filter(|t| t.online_id.is_none()) {
                let json = serde_json::to_string(t).map_err(|e| e.to_string())?;
                stmt.execute(params![path_key(&t.path), json])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn save_fingerprints(&mut self, tracks: &[(Track, String)]) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt=tx.prepare_cached("INSERT INTO tracks(path,payload,fingerprint) VALUES(?1,?2,?3) ON CONFLICT(path) DO UPDATE SET payload=excluded.payload,fingerprint=excluded.fingerprint").map_err(|e|e.to_string())?;
            for (t, fp) in tracks {
                stmt.execute(params![
                    path_key(&t.path),
                    serde_json::to_string(t).map_err(|e| e.to_string())?,
                    fp
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }
    pub fn register_root(&self, path: &Path) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR IGNORE INTO roots(path) VALUES(?1)",
                [path_key(path)],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn set_root_status(&self, path: &Path, status: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE roots SET status=?2 WHERE path=?1",
                params![path_key(path), status],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn roots(&self) -> Result<Vec<(PathBuf, String)>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT path,status FROM roots")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    PathBuf::from(r.get::<_, String>(0)?),
                    r.get::<_, String>(1)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.map(|r| r.map_err(|e| e.to_string())).collect()
    }
}
pub fn load(path: &Path) -> Result<Vec<Track>, String> {
    Index::open(path)?.all()
}
pub fn save(path: &Path, tracks: &[Track]) -> Result<(), String> {
    Index::open(path)?.save(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_preserves_offline_metadata_without_touching_sources() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "data/index-unit-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let store = base.join("legacy.json");
        let json = serde_json::json!([{"path":base.join("unmounted/track.flac"),"title":"cached title","artist":"cached artist","album":"cached album","duration":123.0,"art":0,"online_id":null,"remote_cover":null}]);
        let bytes = serde_json::to_vec(&json).unwrap();
        std::fs::write(&store, &bytes).unwrap();
        let index = Index::open(&store).unwrap();
        assert_eq!(index.all().unwrap()[0].title, "cached title");
        assert_eq!(index.roots().unwrap().len(), 1);
        assert_eq!(std::fs::read(&store).unwrap(), bytes);
        drop(index);
        std::fs::write(&store, b"old backup is no longer the active index").unwrap();
        assert_eq!(load(&store).unwrap().len(), 1);
    }
}
