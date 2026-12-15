//! Current-song lookup only; no audio hashing and no library-wide network scan.
use crate::backend::Track;
use md5::{Digest, Md5};
use reimuplayer::{
    music::{
        lyrics::{parse_lrc, Lyrics},
        provider::{MusicProvider, Track as OnlineTrack},
    },
    providers::NeteaseProvider,
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::OnceLock,
    time::{Duration, Instant},
};
pub fn normalized(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn cache_path(t: &Track) -> PathBuf {
    let signature = format!(
        "{}|{}|{}|{}",
        t.title,
        t.artist,
        t.album,
        t.duration.round()
    );
    crate::app_paths::data_dir()
        .join("lyrics-cache")
        .join(format!("{:x}.json", Md5::digest(signature)))
}
#[derive(Serialize, Deserialize)]
struct Cached {
    source: String,
    lines: Vec<(u64, String)>,
    translation: Vec<(u64, String)>,
    roman: Vec<(u64, String)>,
}
fn lrc(lines: &[(u64, String)]) -> String {
    lines
        .iter()
        .map(|(ms, text)| {
            format!(
                "[{:02}:{:02}.{:03}]{}",
                ms / 60000,
                ms / 1000 % 60,
                ms % 1000,
                text.replace(['\r', '\n'], " ")
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn cached(t: &Track) -> Option<(Lyrics, String)> {
    let path = cache_path(t);
    if std::fs::metadata(&path).ok()?.len() > 2 * 1024 * 1024 {
        return None;
    }
    let data: Cached = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let mut lyrics = parse_lrc(&lrc(&data.lines));
    lyrics.translation = parse_lrc(&lrc(&data.translation)).lines;
    lyrics.roman = parse_lrc(&lrc(&data.roman)).lines;
    (!lyrics.is_empty()).then_some((lyrics, data.source))
}
pub fn save(t: &Track, lyrics: &Lyrics, source: &str) -> Result<(), String> {
    let lines = |v: &Vec<reimuplayer::music::lyrics::LyricLine>| {
        v.iter().map(|l| (l.start_ms, l.text.clone())).collect()
    };
    let data = Cached {
        source: source.into(),
        lines: lines(&lyrics.lines),
        translation: lines(&lyrics.translation),
        roman: lines(&lyrics.roman),
    };
    let path = cache_path(t);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = WRITER.lock().map_err(|e| e.to_string())?;
    let pending = path.with_extension(format!("{}.pending", std::process::id()));
    std::fs::write(
        &pending,
        serde_json::to_vec(&data).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    std::fs::rename(pending, path).map_err(|e| e.to_string())
}
pub fn score(local: &Track, title: &str, artist: &str, album: &str, duration: f64) -> u32 {
    let title = normalized(title);
    let wanted = normalized(&local.title);
    if wanted.is_empty() || title.is_empty() {
        return 0;
    }
    let exact = title == wanted;
    if !(exact || title.contains(&wanted) && title.len() <= wanted.len() + 16) {
        return 0;
    }
    for version in ["instrumental", "karaoke", "remix", "live", "伴奏", "纯音乐"] {
        if title.contains(version) != wanted.contains(version) {
            return 0;
        }
    }
    let duration_known = duration > 0. && local.duration > 0.;
    let delta = (duration - local.duration).abs();
    if duration_known && delta > 8. {
        return 0;
    }
    let artist = normalized(artist);
    let wanted_artist = normalized(&local.artist);
    let artist_matches = !wanted_artist.is_empty()
        && wanted_artist != normalized("未知艺人")
        && (artist == wanted_artist || artist.contains(&wanted_artist));
    let album = normalized(album);
    let album_matches =
        !album.is_empty() && album == normalized(&local.album) && album != normalized("本地音乐");
    if !(artist_matches || album_matches && duration_known && delta <= 3.) {
        return 0;
    }
    (if exact { 50 } else { 35 })
        + if artist_matches { 30 } else { 0 }
        + if album_matches { 20 } else { 0 }
        + if duration_known && delta <= 3. { 20 } else { 0 }
}
pub async fn candidates(provider: &NeteaseProvider, t: &Track) -> Result<Vec<OnlineTrack>, String> {
    let query = format!(
        "{} {}",
        t.title,
        if t.artist == "未知艺人" {
            ""
        } else {
            &t.artist
        }
    );
    let first = provider.search_songs(&query, 15).await;
    let mut tracks = first.unwrap_or_default();
    if tracks.is_empty() {
        tracks = provider
            .search_songs(&t.title, 15)
            .await
            .map_err(|e| format!("网易云搜索：{e}"))?;
    }
    tracks.sort_by_key(|r| {
        std::cmp::Reverse(score(
            t,
            &r.title,
            &r.artists.join(" / "),
            r.album.as_deref().unwrap_or_default(),
            r.duration_ms.unwrap_or_default() as f64 / 1000.,
        ))
    });
    Ok(tracks)
}
pub async fn selected(provider: &NeteaseProvider, track: &OnlineTrack) -> Result<Lyrics, String> {
    let lyrics = provider
        .lyrics(&track.id)
        .await
        .map_err(|e| format!("网易云歌词：{e}"))?;
    if lyrics.is_empty() {
        return Err("网易云未提供同步歌词".into());
    }
    Ok(lyrics)
}
pub async fn fallback_selected(track: &OnlineTrack, local: &Track) -> Result<Lyrics, String> {
    let selected = Track {
        title: track.title.clone(),
        artist: track.artists.join(" / "),
        album: track.album.clone().unwrap_or_else(|| local.album.clone()),
        duration: track
            .duration_ms
            .map(|d| d as f64 / 1000.)
            .unwrap_or(local.duration),
        ..local.clone()
    };
    lrclib(&selected).await
}
pub async fn resolve(provider: &NeteaseProvider, t: &Track) -> Result<(Lyrics, String), String> {
    let mut errors = Vec::new();
    match candidates(provider, t).await {
        Ok(tracks) => {
            for candidate in tracks
                .into_iter()
                .filter(|r| {
                    score(
                        t,
                        &r.title,
                        &r.artists.join(" / "),
                        r.album.as_deref().unwrap_or_default(),
                        r.duration_ms.unwrap_or_default() as f64 / 1000.,
                    ) >= 80
                })
                .take(3)
            {
                match selected(provider, &candidate).await {
                    Ok(l) => return Ok((l, "网易云音乐".into())),
                    Err(e) => errors.push(e),
                }
            }
        }
        Err(e) => errors.push(e),
    }
    match lrclib(t).await {
        Ok(l) => Ok((l, "LRCLIB".into())),
        Err(e) => {
            errors.push(e);
            Err(format!(
                "未找到可确认版本的同步歌词。{}；可手动选择网易云版本。",
                errors.join("；")
            ))
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    track_name: String,
    artist_name: String,
    #[serde(default)]
    album_name: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    instrumental: bool,
    synced_lyrics: Option<String>,
}
async fn request(endpoint: &str, params: &[(&str, String)]) -> Result<serde_json::Value, String> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    static GATE: OnceLock<tokio::sync::Mutex<Option<Instant>>> = OnceLock::new();
    let mut next = GATE
        .get_or_init(|| tokio::sync::Mutex::new(None))
        .lock()
        .await;
    if let Some(when) = *next {
        if when > Instant::now() {
            let delay = when - Instant::now();
            if delay > Duration::from_secs(2) {
                return Err("LRCLIB 请求限流，请稍后重试".into());
            }
            tokio::time::sleep(delay).await;
        }
    }
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent("Reimu-WP/0.1.0 (local development preview)")
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(4))
            .build()
            .expect("HTTP client")
    });
    *next = Some(Instant::now() + Duration::from_millis(300));
    let mut response = client
        .get(format!("https://lrclib.net/api/{endpoint}"))
        .query(params)
        .send()
        .await
        .map_err(|e| format!("LRCLIB 网络错误：{e}"))?;
    if response.status().as_u16() == 429 || response.status().as_u16() == 503 {
        let seconds = response
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(60);
        *next = Instant::now().checked_add(Duration::from_secs(seconds));
        return Err("LRCLIB 请求限流，请稍后重试".into());
    }
    if !response.status().is_success() {
        return Err(format!("LRCLIB HTTP {}", response.status()));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err("歌词响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("LRCLIB 响应无效：{e}"))
}
async fn lrclib(t: &Track) -> Result<Lyrics, String> {
    let mut params = vec![
        ("track_name", t.title.clone()),
        ("artist_name", t.artist.clone()),
        ("album_name", t.album.clone()),
    ];
    if t.duration >= 1. && t.duration <= 3600. {
        params.push(("duration", t.duration.round().to_string()));
    }
    if let Ok(value) = request("get", &params).await {
        if let Ok(record) = serde_json::from_value::<Record>(value) {
            if let Some(l) = record_lyrics(t, &record) {
                return Ok(l);
            }
        }
    }
    let value = request(
        "search",
        &[
            ("track_name", t.title.clone()),
            ("artist_name", t.artist.clone()),
        ],
    )
    .await?;
    let mut records: Vec<Record> = serde_json::from_value(value).map_err(|e| e.to_string())?;
    records.sort_by_key(|r| {
        std::cmp::Reverse(score(
            t,
            &r.track_name,
            &r.artist_name,
            &r.album_name,
            r.duration,
        ))
    });
    records
        .iter()
        .find_map(|r| record_lyrics(t, r))
        .ok_or("LRCLIB 无匹配的同步歌词".into())
}
fn record_lyrics(t: &Track, r: &Record) -> Option<Lyrics> {
    if r.instrumental || score(t, &r.track_name, &r.artist_name, &r.album_name, r.duration) < 80 {
        return None;
    }
    let lyrics = parse_lrc(r.synced_lyrics.as_deref()?);
    (!lyrics.is_empty()).then_some(lyrics)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn local() -> Track {
        Track {
            path: PathBuf::from("offline/music.flac"),
            title: "Bad Apple!!".into(),
            artist: "のみこ".into(),
            album: "Lovelight".into(),
            duration: 319.,
            art: 0,
            unavailable: false,
            online_id: None,
            remote_cover: None,
            saved_lyrics: None,
        }
    }
    #[test]
    fn version_ranking_rejects_wrong_artist_duration_and_remix() {
        let t = local();
        assert!(score(&t, "Bad Apple!!", "のみこ", "Lovelight", 319.) >= 80);
        assert!(score(&t, "Bad Apple!!", "nomico", "Lovelight", 319.) >= 80);
        assert_eq!(score(&t, "Bad Apple!!", "other", "other", 319.), 0);
        assert_eq!(
            score(&t, "Bad Apple!! (Remix)", "のみこ", "Lovelight", 319.),
            0
        );
        assert_eq!(score(&t, "Bad Apple!!", "のみこ", "Lovelight", 250.), 0);
    }
    #[test]
    fn cache_roundtrip_keeps_timing_and_translation() {
        let mut t = local();
        t.title = format!("cache QA {}", std::process::id());
        let mut lyrics = parse_lrc("[00:01.234]QA original\n[00:04.567]QA second");
        lyrics.translation = parse_lrc("[00:01.234]QA translation").lines;
        save(&t, &lyrics, "QA").unwrap();
        let (restored, source) = cached(&t).unwrap();
        assert_eq!(restored.lines, lyrics.lines);
        assert_eq!(restored.translation, lyrics.translation);
        assert_eq!(source, "QA");
    }
    #[test]
    #[ignore = "Live external lyrics services; run explicitly"]
    fn live_lookup() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let t = local();
            let provider = NeteaseProvider::new();
            let tracks = candidates(&provider, &t).await.unwrap();
            println!("Candidates: {}", tracks.len());
            for r in tracks.iter().take(3) {
                println!(
                    "id={} title={} artist={:?} album={:?} duration={:?} score={}",
                    r.id,
                    r.title,
                    r.artists,
                    r.album,
                    r.duration_ms,
                    score(
                        &t,
                        &r.title,
                        &r.artists.join(" / "),
                        r.album.as_deref().unwrap_or_default(),
                        r.duration_ms.unwrap_or_default() as f64 / 1000.
                    )
                );
            }
            let (l, source) = resolve(&provider, &t).await.unwrap();
            println!("Resolved: source={source}, synced_lines={}", l.lines.len());
            assert!(l.lines.len() > 10);
        });
    }
    #[test]
    #[ignore = "Live external LRCLIB service; run explicitly"]
    fn live_lrclib() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let mut t = local();
            t.title = "I Want to Live".into();
            t.artist = "Borislav Slavov".into();
            t.album = "Baldur's Gate 3 (Original Game Soundtrack)".into();
            t.duration = 233.;
            let lyrics = lrclib(&t).await.unwrap();
            println!(
                "LRCLIB signature lookup: synced_lines={}",
                lyrics.lines.len()
            );
            assert!(lyrics.lines.len() > 10);
        });
    }
}
