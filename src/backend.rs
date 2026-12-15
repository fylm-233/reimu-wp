//! UI-independent worker. All decoding, metadata IO and playback stay off the UI thread.
use reimuplayer::{AudioEngine, PlaybackController, PlaybackState, RodioEngine};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub art: usize,
    #[serde(default)]
    pub unavailable: bool,
    pub online_id: Option<String>,
    pub remote_cover: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::library_store::matched_lyrics"
    )]
    pub saved_lyrics: Option<reimuplayer::music::lyrics::Lyrics>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub tracks: Arc<Vec<Track>>,
    pub featured: Option<usize>,
    pub current: Option<usize>,
    pub playing: bool,
    pub ended: bool,
    pub position: f64,
    pub duration: f64,
    pub volume: f32,
    pub repeat: u8,
    pub local_queue: Arc<Vec<usize>>,
    pub random_order: Arc<crate::play_order::RandomOrder>,
    pub error: Option<String>,
    pub cover: Option<String>,
    pub lyrics: Option<Arc<reimuplayer::music::lyrics::Lyrics>>,
    pub lyric_status: Option<String>,
    pub scanning: bool,
    pub scan_jobs: usize,
    pub scan_status: Option<String>,
}
impl Snapshot {
    pub fn current_track(&self) -> Option<&Track> {
        self.current.and_then(|i| self.tracks.get(i))
    }
    pub fn filtered(&self, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return (0..self.tracks.len()).collect();
        }
        self.tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                format!("{} {} {}", t.title, t.artist, t.album)
                    .to_lowercase()
                    .contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }
}
#[derive(Clone, Debug)]
pub enum Command {
    LyricsUpdate {
        path: PathBuf,
        lyrics: Option<reimuplayer::music::lyrics::Lyrics>,
        message: String,
    },
    ScanStarted,
    ScanBatch(Vec<Track>),
    ScanFinished(Result<crate::folder_scan::ScanReport, String>),
    Import(Vec<PathBuf>),
    Enrich {
        path: PathBuf,
        cover: Option<String>,
        lyrics: Option<reimuplayer::music::lyrics::Lyrics>,
    },
    Online {
        path: PathBuf,
        track: reimuplayer::music::provider::Track,
        lyrics: Option<reimuplayer::music::lyrics::Lyrics>,
    },
    Select(usize),
    PlayLocal {
        indices: Vec<usize>,
        shuffle: bool,
    },
    Toggle,
    SetPlaying(bool),
    SkipPrevious,
    Next,
    Previous,
    Seek(f64),
    Volume(f32),
    Repeat,
    Mode(u8),
    Dismiss,
}
#[derive(Clone)]
pub struct Backend {
    tx: mpsc::SyncSender<Command>,
    state: Arc<Mutex<Snapshot>>,
    scan_gate: Arc<Mutex<()>>,
}
impl Backend {
    #[cfg(test)]
    pub(crate) fn test_stub() -> Self {
        let (tx, _rx) = mpsc::sync_channel(1);
        Self {
            tx,
            state: Arc::new(Mutex::new(Snapshot::default())),
            scan_gate: Arc::new(Mutex::new(())),
        }
    }
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::sync_channel(64);
        let prefs = crate::preferences::load();
        let state = Arc::new(Mutex::new(Snapshot {
            volume: prefs.volume,
            repeat: prefs.repeat,
            ..Default::default()
        }));
        let output = state.clone();
        std::thread::spawn(move || {
            let restored = crate::library_store::load(&crate::library_store::location());
            let mut local = Snapshot {
                volume: prefs.volume,
                repeat: prefs.repeat,
                tracks: restored.as_ref().cloned().unwrap_or_default().into(),
                error: restored.err(),
                ..Default::default()
            };
            #[cfg(feature = "test-fixtures")]
            if std::env::args().any(|a| a == "--test-window" || a == "--smoke-audio") {
                local.tracks = demo_tracks().unwrap_or_default().into();
            }
            choose_featured(&mut local);
            *output.lock().unwrap_or_else(|p| p.into_inner()) = local.clone();
            let mut player = match RodioEngine::open() {
                Ok(engine) => Some(PlaybackController::new(engine)),
                Err(e) => {
                    local.error = Some(format!("无法打开音频设备：{e}"));
                    None
                }
            };
            if let Some(p) = player.as_mut() {
                let _ = p.set_volume(local.volume);
            }
            let launch_files: Vec<_> = std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .filter(|p| {
                    p.is_file()
                        && p.extension().is_some_and(|e| {
                            matches!(
                                e.to_string_lossy().to_ascii_lowercase().as_str(),
                                "mp3" | "flac" | "wav" | "ogg"
                            )
                        })
                })
                .collect();
            if !launch_files.is_empty() {
                if let Err(e) = handle(Command::Import(launch_files), &mut local, &mut player) {
                    local.error = Some(e);
                }
                if let Err(e) =
                    crate::library_store::save(&crate::library_store::location(), &local.tracks)
                {
                    local.error = Some(e);
                }
            }
            loop {
                match rx.recv_timeout(Duration::from_millis(80)) {
                    Ok(command) => {
                        let persist =
                            matches!(command, Command::Import(_) | Command::Enrich { .. });
                        if let Err(e) = handle(command, &mut local, &mut player) {
                            local.error = Some(e);
                        }
                        if persist {
                            if let Err(e) = crate::library_store::save(
                                &crate::library_store::location(),
                                &local.tracks,
                            ) {
                                local.error = Some(e);
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                if let Some(p) = player.as_mut() {
                    if matches!(p.poll(), PlaybackState::Ended)
                        && !local.ended
                        && local
                            .current_track()
                            .and_then(|t| t.online_id.as_ref())
                            .is_none()
                    {
                        let next = local_step(&mut local, false, false);
                        if let Some(i) = next {
                            if let Err(e) = select(p, &mut local, i) {
                                local.error = Some(e);
                            }
                        }
                    }
                    local.playing = matches!(p.state(), PlaybackState::Playing);
                    local.ended = matches!(p.state(), PlaybackState::Ended);
                    local.position = p.progress().position.as_secs_f64();
                    local.duration = p
                        .progress()
                        .total
                        .map(|d| d.as_secs_f64())
                        .unwrap_or_default();
                }
                *output.lock().unwrap_or_else(|p| p.into_inner()) = local.clone();
            }
        });
        let backend = Self {
            tx,
            state,
            scan_gate: Arc::new(Mutex::new(())),
        };
        let refresh = backend.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(3));
            loop {
                refresh.refresh_roots();
                std::thread::sleep(Duration::from_secs(300));
            }
        });
        for dir in std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
        {
            backend.scan_folder(dir);
        }
        backend
    }
    pub fn refresh_roots(&self) {
        let backend = self.clone();
        std::thread::spawn(move || {
            if let Ok(index) = crate::library_store::Index::open(&crate::library_store::location())
            {
                if let Ok(roots) = index.roots() {
                    for (root, _) in roots {
                        backend.scan_now(root);
                    }
                }
            }
        });
    }
    pub fn scan_folder(&self, path: PathBuf) {
        let backend = self.clone();
        std::thread::spawn(move || backend.scan_now(path));
    }
    fn scan_now(&self, path: PathBuf) {
        let backend = self;
        let _guard = backend.scan_gate.lock().unwrap_or_else(|p| p.into_inner());
        if backend.tx.send(Command::ScanStarted).is_err() {
            return;
        }
        let result = crate::folder_scan::scan_incremental(
            &path,
            &crate::library_store::location(),
            |tracks| {
                let _ = backend.tx.send(Command::ScanBatch(tracks));
            },
            || {
                if backend
                    .state
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .playing
                {
                    std::thread::sleep(Duration::from_millis(4));
                }
            },
        );
        let _ = backend.tx.send(Command::ScanFinished(result));
    }
    pub fn send(&self, command: Command) {
        if let Err(error) = self.tx.try_send(command) {
            self.state.lock().unwrap_or_else(|p| p.into_inner()).error =
                Some(format!("操作暂时未完成，请重试：{error}"));
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}
fn handle<E: AudioEngine>(
    cmd: Command,
    s: &mut Snapshot,
    player: &mut Option<PlaybackController<E>>,
) -> Result<(), String> {
    if let Command::LyricsUpdate {
        path,
        lyrics,
        message,
    } = cmd
    {
        if s.current_track().is_some_and(|t| t.path == path) {
            if let Some(lyrics) = lyrics {
                s.lyrics = Some(Arc::new(lyrics));
            }
            s.lyric_status = Some(message);
        }
        return Ok(());
    }
    if matches!(cmd, Command::ScanStarted) {
        s.scan_jobs += 1;
        s.scanning = true;
        s.scan_status = Some("正在后台检查新增和变更的音乐…".into());
        return Ok(());
    }
    if let Command::ScanBatch(tracks) = cmd {
        let mut lookup: std::collections::HashMap<_, _> = s
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (crate::library_store::path_key(&t.path), i))
            .collect();
        let items = Arc::make_mut(&mut s.tracks);
        for t in tracks {
            let key = crate::library_store::path_key(&t.path);
            if let Some(&i) = lookup.get(&key) {
                if items[i].unavailable != t.unavailable {
                    s.random_order = Arc::default();
                }
                let mut t = t;
                if items[i].saved_lyrics.is_some() {
                    t.saved_lyrics = items[i].saved_lyrics.take();
                }
                items[i] = t;
            } else {
                lookup.insert(key, items.len());
                items.push(t);
            }
        }
        if s.featured.is_none_or(|i| s.tracks[i].unavailable) {
            choose_featured(s);
        }
        return Ok(());
    }
    if let Command::ScanFinished(result) = cmd {
        s.scan_jobs = s.scan_jobs.saturating_sub(1);
        s.scanning = s.scan_jobs > 0;
        match result {
            Ok(r) => {
                s.scan_status = Some(if r.offline {
                    "音乐目录暂时离线，已保留缓存曲库，连接后可刷新。".into()
                } else {
                    format!(
                        "检查完成：新增 {} 首，更新 {} 首，复用 {} 首，离线 {} 首，跳过 {} 项",
                        r.added, r.changed, r.reused, r.missing, r.skipped
                    )
                });
                return Ok(());
            }
            Err(e) => {
                s.scan_status = Some(e.clone());
                return Err(e);
            }
        }
    }
    if let Command::Enrich {
        path,
        cover,
        lyrics,
    } = cmd
    {
        for t in Arc::make_mut(&mut s.tracks) {
            if t.path == path {
                if cover.is_some() {
                    t.remote_cover = cover.clone();
                }
                if lyrics.is_some() {
                    t.saved_lyrics = lyrics.clone();
                }
            }
        }
        if s.current_track().is_some_and(|t| t.path == path) {
            if cover.is_some() {
                s.cover = cover;
            }
            if lyrics.is_some() {
                s.lyrics = lyrics.map(Arc::new);
                s.lyric_status = Some("歌词来源：网易云音乐".into());
            }
        }
        return Ok(());
    }
    if let Command::Online {
        path,
        track,
        lyrics,
    } = cmd
    {
        let item = Track {
            path: path.clone(),
            title: track.title,
            artist: track.artists.join(" / "),
            album: track.album.unwrap_or_default(),
            duration: track.duration_ms.unwrap_or_default() as f64 / 1000.0,
            art: 0,
            unavailable: false,
            online_id: Some(track.id),
            remote_cover: track.cover_url,
            saved_lyrics: lyrics,
        };
        let index = if let Some(i) = s.tracks.iter().position(|t| t.path == path) {
            Arc::make_mut(&mut s.tracks)[i] = item;
            i
        } else {
            Arc::make_mut(&mut s.tracks).push(item);
            s.tracks.len() - 1
        };
        return select(player.as_mut().ok_or("音频设备未就绪")?, s, index);
    }
    if let Command::Import(paths) = cmd {
        let mut failures = Vec::new();
        for path in paths {
            if s.tracks.iter().any(|t| t.path == path) {
                continue;
            }
            match crate::folder_scan::read_track(path) {
                Ok(track) if !s.tracks.iter().any(|t| t.path == track.path) => {
                    Arc::make_mut(&mut s.tracks).push(track)
                }
                Ok(_) => {}
                Err(e) => failures.push(e),
            }
        }
        choose_featured(s);
        return if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("；"))
        };
    }
    if matches!(cmd, Command::Dismiss) {
        s.error = None;
        return Ok(());
    }
    if matches!(cmd, Command::Repeat) {
        s.repeat = (s.repeat + 1) % 4;
        s.random_order = Arc::default();
        return Ok(());
    }
    if let Command::Mode(mode) = cmd {
        s.repeat = mode.min(3);
        s.random_order = Arc::default();
        return Ok(());
    }
    if let Command::PlayLocal { indices, shuffle } = cmd {
        let mut seen = std::collections::HashSet::new();
        let indices: Vec<_> = indices
            .into_iter()
            .filter(|&i| {
                s.tracks
                    .get(i)
                    .is_some_and(|t| t.online_id.is_none() && !t.unavailable)
                    && seen.insert(i)
            })
            .collect();
        if indices.is_empty() {
            return Err("当前列表没有可播放的本地歌曲".into());
        }
        let start = if shuffle {
            rand::random_range(0..indices.len())
        } else {
            0
        };
        let index = first_present(s, &indices, start, false, true)
            .ok_or("当前列表的文件均不可用，请检查音乐目录")?;
        s.local_queue = Arc::new(indices);
        s.repeat = if shuffle { 3 } else { 0 };
        s.random_order = Arc::default();
        return select(player.as_mut().ok_or("音频设备未就绪")?, s, index);
    }
    let p = player.as_mut().ok_or("音频设备未就绪，仍可浏览曲库")?;
    match cmd {
        Command::Select(i) => {
            if !s.local_queue.contains(&i) {
                s.local_queue = Arc::default();
            }
            select(p, s, i)?;
        }
        Command::Toggle | Command::SetPlaying(_) => {
            let playing = matches!(p.state(), PlaybackState::Playing);
            if matches!(cmd,Command::SetPlaying(want) if want==playing) {
                return Ok(());
            }
            if playing {
                p.pause().map_err(|e| e.to_string())?;
            } else if s.current.is_some() {
                p.play().map_err(|e| e.to_string())?;
            } else if let Some(i) = local_step(s, false, true) {
                select(p, s, i)?;
            }
        }
        Command::Next => {
            if let Some(i) = local_step(s, false, true) {
                select(p, s, i)?;
            }
        }
        Command::Previous | Command::SkipPrevious => {
            if matches!(cmd, Command::Previous) && p.progress().position.as_secs_f64() > 3.0 {
                p.seek(Duration::ZERO).map_err(|e| e.to_string())?;
            } else if let Some(i) = local_step(s, true, true) {
                select(p, s, i)?;
            }
        }
        Command::Seek(seconds) if seconds.is_finite() => {
            p.seek(Duration::from_secs_f64(seconds.clamp(0.0, s.duration)))
                .map_err(|e| e.to_string())?;
        }
        Command::Volume(v) => {
            s.volume = v.clamp(0.0, 1.0);
            p.set_volume(s.volume).map_err(|e| e.to_string())?;
        }
        _ => {}
    }
    Ok(())
}
pub fn choose_featured(s: &mut Snapshot) {
    let candidates: Vec<_> = s
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.online_id.is_none() && !t.unavailable)
        .map(|(i, _)| i)
        .collect();
    s.featured = if candidates.is_empty() {
        None
    } else {
        Some(candidates[rand::random_range(0..candidates.len())])
    };
}
fn local_step(s: &mut Snapshot, previous: bool, manual: bool) -> Option<usize> {
    // Preserve the insertion point even when the current track goes offline.
    let mut indices = Vec::new();
    let mut anchor = None;
    let mut add = |i: usize| {
        if Some(i) == s.current {
            anchor = Some(indices.len());
        }
        if s.tracks
            .get(i)
            .is_some_and(|t| t.online_id.is_none() && !t.unavailable)
        {
            indices.push(i);
        }
    };
    if s.local_queue.is_empty() {
        (0..s.tracks.len()).for_each(&mut add);
    } else {
        s.local_queue.iter().copied().for_each(&mut add);
    }
    let at = anchor.filter(|&pos| indices.get(pos).copied() == s.current);
    let wrap = previous || manual || s.repeat > 0;
    let next = if s.repeat == 3 {
        Arc::make_mut(&mut s.random_order).step(at, indices.len(), previous)
    } else if previous {
        previous_index(anchor, indices.len())
    } else if let (None, Some(pos)) = (at, anchor) {
        Some(pos)
    } else {
        next_index(at, indices.len(), s.repeat, manual)
    }?;
    let result = first_present(s, &indices, next, previous, wrap);
    if s.repeat == 3 && result != indices.get(next).copied() {
        s.random_order = Arc::default();
    }
    result
}

// Probe only the selected candidate and any missing successors, once per step.
// A temporarily absent single-file import can play again without a directory scan.
fn first_present(
    s: &Snapshot,
    indices: &[usize],
    mut pos: usize,
    previous: bool,
    wrap: bool,
) -> Option<usize> {
    for _ in 0..indices.len() {
        if pos >= indices.len() {
            if !wrap {
                return None;
            }
            pos = 0;
        }
        let i = indices[pos];
        if s.tracks[i].path.is_file() {
            return Some(i);
        }
        pos = if previous {
            pos.checked_sub(1).unwrap_or(indices.len() - 1)
        } else {
            pos + 1
        };
    }
    None
}
fn select<E: AudioEngine>(
    p: &mut PlaybackController<E>,
    s: &mut Snapshot,
    i: usize,
) -> Result<(), String> {
    let t = s.tracks.get(i).ok_or("曲目已不存在")?;
    if t.unavailable {
        return Err("歌曲暂不可用，请检查文件或刷新曲库".into());
    }
    p.load(&t.path).map_err(|e| e.to_string())?;
    p.play().map_err(|e| e.to_string())?;
    s.cover = t
        .remote_cover
        .clone()
        .or_else(|| crate::media_assets::cover(&t.path));
    let cached = crate::lyrics_online::cached(t);
    s.lyrics = t
        .saved_lyrics
        .clone()
        .or_else(|| crate::media_assets::lyrics(&t.path))
        .or_else(|| cached.as_ref().map(|(l, _)| l.clone()))
        .map(Arc::new);
    s.lyric_status = if s.lyrics.is_some() {
        Some(
            cached
                .map(|(_, source)| format!("歌词来源：{source} · 本机缓存"))
                .unwrap_or("已载入歌词".into()),
        )
    } else {
        None
    };
    s.current = Some(i);
    s.error = None;
    Ok(())
}
pub fn next_index(current: Option<usize>, len: usize, repeat: u8, manual: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match current {
        None => Some(0),
        Some(i) if repeat == 2 && !manual => Some(i.min(len - 1)),
        Some(i) if i + 1 < len => Some(i + 1),
        _ if repeat > 0 || manual => Some(0),
        _ => None,
    }
}
pub fn previous_index(current: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        None
    } else {
        Some(
            current
                .unwrap_or(0)
                .checked_sub(1)
                .unwrap_or(len - 1)
                .min(len - 1),
        )
    }
}
pub fn clock(seconds: f64) -> String {
    let n = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    format!("{}:{:02}", n / 60, n % 60)
}

/// Original synthesized audio fixtures; no external music or network is required.
#[cfg(any(test, feature = "test-fixtures"))]
fn demo_tracks() -> std::io::Result<Vec<Track>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data/demo");
    std::fs::create_dir_all(&root)?;
    let songs = [
        ("微光", "Reimu Sessions", "晨间漫游", 220.0),
        ("After the rain", "Reimu Sessions", "晨间漫游", 174.61),
        ("浮游", "Studio Reimu", "慢一点也没关系", 196.0),
        ("Blue hour", "Studio Reimu", "慢一点也没关系", 164.81),
    ];
    let mut result = Vec::new();
    for (i, (title, artist, album, frequency)) in songs.iter().enumerate() {
        let path = root.join(format!("reimu-session-{i}.wav"));
        if !path.exists() {
            synth_wav(&path, *frequency)?;
        }
        result.push(Track {
            path,
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration: 32.0,
            art: i,
            unavailable: false,
            online_id: None,
            remote_cover: None,
            saved_lyrics: None,
        });
    }
    Ok(result)
}
#[cfg(any(test, feature = "test-fixtures"))]
fn synth_wav(path: &std::path::Path, base: f64) -> std::io::Result<()> {
    use std::io::{BufWriter, Write};
    let mut file = BufWriter::new(std::fs::File::create(path)?);
    let rate = 22050u32;
    let samples = rate * 32;
    let data_size = samples * 2;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + data_size).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&rate.to_le_bytes())?;
    file.write_all(&(rate * 2).to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_size.to_le_bytes())?;
    for n in 0..samples {
        let t = n as f64 / rate as f64;
        let envelope = (t / 1.5).min(1.0) * ((32.0 - t) / 2.0).min(1.0);
        let phase = std::f64::consts::TAU * t;
        let wave = (phase * base).sin() * 0.09
            + (phase * base * 1.5).sin() * 0.045
            + (phase * base * 2.0).sin() * 0.025;
        let pulse = 0.7 + 0.3 * (phase * 0.14).sin();
        file.write_all(&((wave * envelope * pulse * i16::MAX as f64) as i16).to_le_bytes())?;
    }
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_before_refresh_does_not_block_next_or_wrap_forever() {
        let mut tracks = demo_tracks().unwrap();
        tracks[1].path = PathBuf::new();
        let mut s = Snapshot {
            tracks: tracks.into(),
            current: Some(0),
            ..Default::default()
        };
        assert_eq!(local_step(&mut s, false, false), Some(2));
        s.current = Some(2);
        assert_eq!(local_step(&mut s, true, true), Some(0));
        s.local_queue = Arc::new(vec![1]);
        assert_eq!(local_step(&mut s, false, true), None);
    }
    #[test]
    fn offline_tracks_are_skipped_in_default_and_scoped_queues() {
        let mut s = Snapshot {
            tracks: demo_tracks().unwrap().into(),
            current: Some(0),
            ..Default::default()
        };
        Arc::make_mut(&mut s.tracks)[1].unavailable = true;
        for queue in [vec![], vec![0, 1, 2]] {
            s.local_queue = Arc::new(queue);
            s.current = Some(0);
            assert_eq!(local_step(&mut s, false, true), Some(2));
            assert_eq!(local_step(&mut s, false, false), Some(2));
            s.current = Some(2);
            assert_eq!(local_step(&mut s, true, true), Some(0));
            s.current = Some(1);
            assert_eq!(local_step(&mut s, false, false), Some(2));
            assert_eq!(local_step(&mut s, true, true), Some(0));
        }
        s.current = Some(0);
        s.repeat = 3;
        assert_eq!(local_step(&mut s, false, false), Some(2));
        for t in Arc::make_mut(&mut s.tracks) {
            t.unavailable = true;
        }
        assert_eq!(local_step(&mut s, false, true), None);
        assert_eq!(local_step(&mut s, true, true), None);
    }
    #[test]
    fn play_all_keeps_current_local_scope_and_shuffle_mode() {
        let tracks = demo_tracks().unwrap();
        let mut s = Snapshot {
            tracks: tracks.into(),
            ..Default::default()
        };
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        handle(
            Command::PlayLocal {
                indices: vec![2, 3, 2, 999],
                shuffle: false,
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.current, Some(2));
        assert_eq!(*s.local_queue, vec![2, 3]);
        handle(Command::Next, &mut s, &mut player).unwrap();
        assert_eq!(s.current, Some(3));
        handle(
            Command::PlayLocal {
                indices: vec![2, 3],
                shuffle: true,
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.repeat, 3);
        assert!(s.current.is_some_and(|i| i == 2 || i == 3));
        let previous = s.current;
        handle(Command::Next, &mut s, &mut player).unwrap();
        assert_ne!(s.current, previous);
    }
    #[test]
    fn library_roundtrip_and_featured_never_selects_online_cache() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/library-store-test");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("library.json");
        let mut tracks = demo_tracks().unwrap();
        let mut remote = tracks[0].clone();
        remote.online_id = Some("123".into());
        tracks.push(remote);
        crate::library_store::save(&path, &tracks).unwrap();
        crate::library_store::save(&path, &tracks).unwrap();
        let restored = crate::library_store::load(&path).unwrap();
        assert_eq!(restored.len(), 4);
        assert_eq!(restored[1].path, tracks[1].path);
        let mut s = Snapshot {
            tracks: tracks.into(),
            ..Default::default()
        };
        for _ in 0..100 {
            choose_featured(&mut s);
            assert!(s.featured.unwrap() < 4);
        }
        Arc::make_mut(&mut s.tracks).clear();
        choose_featured(&mut s);
        assert!(s.featured.is_none());
        assert!(crate::library_store::load(&root.join("never-created.json"))
            .unwrap()
            .is_empty());
    }
    #[test]
    fn progress_snapshots_share_library_and_copy_only_on_change() {
        let mut a = Snapshot {
            tracks: demo_tracks().unwrap().into(),
            ..Default::default()
        };
        let b = a.clone();
        a.position = 8.0;
        assert!(Arc::ptr_eq(&a.tracks, &b.tracks));
        Arc::make_mut(&mut a.tracks)[0].unavailable = true;
        assert!(!b.tracks[0].unavailable);
    }
    #[test]
    fn queue_boundaries_and_repeat() {
        assert_eq!(next_index(None, 0, 1, true), None);
        assert_eq!(next_index(Some(3), 4, 0, false), None);
        assert_eq!(next_index(Some(3), 4, 1, false), Some(0));
        assert_eq!(next_index(Some(2), 4, 2, false), Some(2));
        assert_eq!(next_index(Some(2), 4, 2, true), Some(3));
        assert_eq!(previous_index(Some(0), 4), Some(3));
    }
    #[test]
    fn late_lyrics_and_failed_match_preserve_current_song() {
        let tracks = demo_tracks().unwrap();
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        let mut s = Snapshot {
            tracks: tracks.into(),
            ..Default::default()
        };
        handle(Command::Select(0), &mut s, &mut player).unwrap();
        let original = s.cover.clone();
        let lyric = reimuplayer::music::lyrics::parse_lrc("[00:01.00]QA current");
        handle(
            Command::LyricsUpdate {
                path: s.tracks[0].path.clone(),
                lyrics: Some(lyric.clone()),
                message: "QA source".into(),
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        handle(
            Command::LyricsUpdate {
                path: s.tracks[1].path.clone(),
                lyrics: Some(reimuplayer::music::lyrics::parse_lrc("[00:01.00]QA other")),
                message: "other source".into(),
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.lyrics.as_deref(), Some(&lyric));
        assert_eq!(s.lyric_status.as_deref(), Some("QA source"));
        handle(
            Command::Enrich {
                path: s.tracks[0].path.clone(),
                cover: None,
                lyrics: None,
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.lyrics.as_deref(), Some(&lyric));
        assert_eq!(s.cover, original);
        let copy = s.clone();
        assert!(Arc::ptr_eq(
            s.lyrics.as_ref().unwrap(),
            copy.lyrics.as_ref().unwrap()
        ));
    }
    #[test]
    fn matching_other_track_does_not_replace_current_artwork() {
        let tracks = demo_tracks().unwrap();
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        let mut s = Snapshot {
            tracks: tracks.into(),
            ..Default::default()
        };
        handle(Command::Select(0), &mut s, &mut player).unwrap();
        let lyrics = reimuplayer::music::lyrics::parse_lrc("[00:01.00]matched lyric");
        handle(
            Command::Enrich {
                path: s.tracks[1].path.clone(),
                cover: Some("https://example.invalid/cover.jpg".into()),
                lyrics: Some(lyrics.clone()),
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.current, Some(0));
        assert_ne!(
            s.cover.as_deref(),
            Some("https://example.invalid/cover.jpg")
        );
        handle(Command::Select(1), &mut s, &mut player).unwrap();
        assert_eq!(s.lyrics.as_deref(), Some(&lyrics));
        assert_eq!(
            s.cover.as_deref(),
            Some("https://example.invalid/cover.jpg")
        );
        assert!(s.current_track().unwrap().online_id.is_none());
    }
    #[test]
    fn online_metadata_and_lyrics_survive_reselect() {
        let fixture = demo_tracks().unwrap().remove(0);
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        let mut s = Snapshot::default();
        let remote = reimuplayer::music::provider::Track {
            id: "123".into(),
            title: "remote title".into(),
            cover_url: Some("https://example.invalid/album.jpg".into()),
            ..Default::default()
        };
        let lyrics = reimuplayer::music::lyrics::parse_lrc("[00:00.00]online lyric");
        handle(
            Command::Online {
                path: fixture.path,
                track: remote,
                lyrics: Some(lyrics.clone()),
            },
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.current_track().unwrap().online_id.as_deref(), Some("123"));
        handle(Command::Select(0), &mut s, &mut player).unwrap();
        assert_eq!(s.lyrics.as_deref(), Some(&lyrics));
        assert_eq!(s.current_track().unwrap().title, "remote title");
        assert_eq!(s.tracks.len(), 1);
    }
    #[test]
    fn system_play_and_pause_are_idempotent_and_previous_skips() {
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        let mut s = Snapshot {
            tracks: demo_tracks().unwrap().into(),
            ..Default::default()
        };
        handle(Command::Select(1), &mut s, &mut player).unwrap();
        for want in [true, true, false, false, true] {
            handle(Command::SetPlaying(want), &mut s, &mut player).unwrap();
            assert_eq!(
                matches!(player.as_ref().unwrap().state(), PlaybackState::Playing),
                want
            );
        }
        s.duration = 32.0;
        handle(Command::Seek(10.0), &mut s, &mut player).unwrap();
        handle(Command::SkipPrevious, &mut s, &mut player).unwrap();
        assert_eq!(s.current, Some(0));
    }
    #[test]
    fn backend_loads_real_metadata_and_controls_existing_controller() {
        let tracks = demo_tracks().unwrap();
        let mut player = Some(PlaybackController::new(reimuplayer::MockEngine::new()));
        let mut s = Snapshot {
            tracks: tracks.clone().into(),
            ..Default::default()
        };
        handle(Command::Select(1), &mut s, &mut player).unwrap();
        assert_eq!(s.current, Some(1));
        assert!(matches!(
            player.as_ref().unwrap().state(),
            PlaybackState::Playing
        ));
        handle(Command::Toggle, &mut s, &mut player).unwrap();
        assert!(matches!(
            player.as_ref().unwrap().state(),
            PlaybackState::Paused
        ));
        let count = s.tracks.len();
        handle(
            Command::Import(vec![tracks[0].path.clone()]),
            &mut s,
            &mut player,
        )
        .unwrap();
        assert_eq!(s.tracks.len(), count);
        assert_eq!(s.filtered("AFTER"), vec![1]);
    }
}
