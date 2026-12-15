//! Incremental worker: directory metadata first, audio/tag reads only on change.
use crate::{
    backend::Track,
    library_store::{path_key, Index},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};
#[derive(Clone, Debug, Default)]
pub struct ScanReport {
    pub found: usize,
    pub added: usize,
    pub changed: usize,
    pub reused: usize,
    pub missing: usize,
    pub skipped: usize,
    pub offline: bool,
}
pub fn audio_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_ascii_lowercase().as_str(),
            "mp3" | "flac" | "wav" | "ogg"
        )
    })
}
pub fn read_track(path: PathBuf) -> Result<Track, String> {
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let info = reimuplayer::load_media(path.clone()).map_err(|e| e.to_string())?;
    Ok(Track {
        title: info.display_title(),
        artist: info.display_artist(),
        album: info.tags.album.unwrap_or("本地音乐".into()),
        duration: info.duration.map(|d| d.as_secs_f64()).unwrap_or_default(),
        art: 0,
        unavailable: false,
        online_id: None,
        remote_cover: crate::media_assets::cover(&path),
        saved_lyrics: None,
        path,
    })
}
fn stamp(meta: &std::fs::Metadata) -> String {
    format!(
        "{}:{}",
        meta.len(),
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    )
}
fn flush(
    index: &mut Index,
    batch: &mut Vec<(Track, String)>,
    emit: &mut impl FnMut(Vec<Track>),
) -> Result<(), String> {
    if batch.is_empty() {
        return Ok(());
    }
    index.save_fingerprints(batch)?;
    emit(batch.drain(..).map(|(t, _)| t).collect());
    Ok(())
}
pub fn scan_incremental(
    root: &Path,
    store: &Path,
    mut emit: impl FnMut(Vec<Track>),
    mut yield_io: impl FnMut(),
) -> Result<ScanReport, String> {
    let mut index = Index::open(store)?;
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    index.register_root(&root)?;
    let before: HashMap<_, _> = index
        .under(&root)?
        .into_iter()
        .map(|t| (path_key(&t.path), t))
        .collect();
    let mut report = ScanReport::default();
    let mut batch = Vec::new();
    if !root.is_dir() {
        report.offline = true;
        index.set_root_status(&root, "离线")?;
        for mut t in before.into_values() {
            if !t.unavailable {
                t.unavailable = true;
                batch.push((t, "offline".into()));
                if batch.len() >= 64 {
                    flush(&mut index, &mut batch, &mut emit)?;
                }
            }
        }
        flush(&mut index, &mut batch, &mut emit)?;
        return Ok(report);
    }
    let mut dirs = vec![root.clone()];
    let mut seen = HashSet::new();
    let mut files = HashSet::new();
    let mut last_emit = std::time::Instant::now();
    while let Some(dir) = dirs.pop() {
        if !seen.insert(path_key(&dir)) {
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => {
                report.skipped += 1;
                continue;
            }
        };
        let mut audio = Vec::new();
        let mut sidecars = HashMap::new();
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => {
                    report.skipped += 1;
                    continue;
                }
            };
            let kind = match entry.file_type() {
                Ok(k) => k,
                Err(_) => {
                    report.skipped += 1;
                    continue;
                }
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                dirs.push(entry.path());
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let path = entry.path();
            let ext = path
                .extension()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if audio_file(&path) {
                match entry.metadata() {
                    Ok(m) => audio.push((path, stamp(&m))),
                    Err(_) => report.skipped += 1,
                }
            } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                if let Ok(m) = entry.metadata() {
                    sidecars.insert(path_key(&path), stamp(&m));
                }
            }
        }
        audio.sort_by(|a, b| a.0.cmp(&b.0));
        for (path, mut fingerprint) in audio {
            let key = path_key(&path);
            if !files.insert(key.clone()) {
                continue;
            }
            report.found += 1;
            for candidate in [
                path.with_extension("jpg"),
                path.with_extension("png"),
                dir.join("cover.jpg"),
                dir.join("cover.png"),
                dir.join("folder.jpg"),
                dir.join("folder.png"),
            ] {
                fingerprint.push('|');
                fingerprint.push_str(
                    sidecars
                        .get(&path_key(&candidate))
                        .map(String::as_str)
                        .unwrap_or("-"),
                );
            }
            if index.cached(&path, &fingerprint)?.is_some() {
                report.reused += 1;
                continue;
            }
            yield_io();
            match read_track(path) {
                Ok(mut t) => {
                    if let Some(old) = before.get(&key) {
                        report.changed += 1;
                        t.saved_lyrics = old.saved_lyrics.clone();
                        if t.remote_cover.is_none()
                            && old
                                .remote_cover
                                .as_ref()
                                .is_some_and(|u| u.starts_with("https://"))
                        {
                            t.remote_cover = old.remote_cover.clone();
                        }
                    } else {
                        report.added += 1;
                    }
                    batch.push((t, fingerprint));
                }
                Err(_) => report.skipped += 1,
            }
            if batch.len() >= 64 || last_emit.elapsed() > std::time::Duration::from_millis(150) {
                flush(&mut index, &mut batch, &mut emit)?;
                last_emit = std::time::Instant::now();
            }
        }
    }
    // Only a completed, error-free enumeration can establish that a file disappeared.
    if report.skipped == 0 {
        for (key, mut t) in before {
            if !files.contains(&key) && !t.unavailable {
                t.unavailable = true;
                report.missing += 1;
                batch.push((t, "missing".into()));
                if batch.len() >= 64 {
                    flush(&mut index, &mut batch, &mut emit)?;
                }
            }
        }
    }
    flush(&mut index, &mut batch, &mut emit)?;
    index.set_root_status(&root, "在线")?;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incremental_reuse_change_and_offline_keep_index() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "data/incremental-unit-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        let store = dir.join("index.json");
        let audio = dir.join("nested/track.WAV");
        std::fs::write(&audio, b"fixture").unwrap();
        std::fs::write(dir.join("cover.png"), b"not audio").unwrap();
        let mut parsed = Vec::new();
        scan_incremental(&dir, &store, |t| parsed.extend(t), || {}).unwrap();
        let second = scan_incremental(
            &dir,
            &store,
            |_| panic!("unchanged audio must not be parsed"),
            || panic!("unchanged source must not be opened"),
        )
        .unwrap();
        assert_eq!(second.reused, 1);
        let mut lyrics = reimuplayer::music::lyrics::parse_lrc("[00:01.00]Original");
        lyrics.translation = reimuplayer::music::lyrics::parse_lrc("[00:01.00]翻译").lines;
        parsed[0].saved_lyrics = Some(lyrics.clone());
        Index::open(&store).unwrap().save(&parsed).unwrap();
        std::fs::write(&audio, b"changed fixture with different size").unwrap();
        let third = scan_incremental(&dir, &store, |_| {}, || {}).unwrap();
        assert_eq!(third.changed, 1);
        let loaded = Index::open(&store).unwrap().all().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].saved_lyrics.as_ref(), Some(&lyrics));
        // A source can be offline while its cached metadata still loads.
        let elsewhere = dir.join("offline-root");
        let mut old = loaded[0].clone();
        old.path = elsewhere.join("gone.wav");
        Index::open(&store).unwrap().save(&[old]).unwrap();
        let offline = scan_incremental(&elsewhere, &store, |_| {}, || {}).unwrap();
        assert!(offline.offline);
        assert_eq!(Index::open(&store).unwrap().all().unwrap().len(), 2);
    }
}
