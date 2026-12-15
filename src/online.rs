use crate::backend::{Backend, Command};
use base64::{engine::general_purpose::STANDARD, Engine};
use reimuplayer::{
    music::{
        online_playback::OnlineTrackLoader,
        provider::{
            FeaturedKind, LoginState, MusicProvider, PlaylistSummary, QualityCeiling, Track,
        },
    },
    providers::{HttpAudioFetcher, NeteaseProvider},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
};

/// 歌单每页条数。与 `vendor/reimu-core` 的 `MAX_PLAYLIST_LIMIT`（200）及
/// 参考产物 `PLAYLIST_PAGE` 对齐，正好不被 Provider 截断。
const PLAYLIST_PAGE: u32 = 200;
/// 自动续取两页之间的间隔。对齐参考产物「每次只续一页，间隔至少 750ms」，
/// 与是否滚动到底无关，避免短时间内把上千首歌单一口气拉完。
const PLAYLIST_PREFETCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(750);
/// 喜欢列表的详情分块大小。对齐参考产物 `SYNC_DETAILS_CHUNK`，
/// 不设总条数上限，按块串行取完全部 ID。
const LIKED_DETAILS_CHUNK: usize = 200;

#[derive(Clone, Default, PartialEq)]
pub struct View {
    pub content_revision: u64,
    pub resource_key: String,
    pub can_back: bool,
    pub filter: String,
    pub tracks: Vec<Track>,
    pub queue: Vec<Track>,
    pub queue_index: usize,
    pub playlists: Vec<PlaylistSummary>,
    pub title: String,
    pub busy: bool,
    pub error: Option<String>,
    pub playback: String,
    pub account: String,
    pub logged_in: bool,
    pub auth_revision: u64,
    pub session_note: String,
    pub qr: Option<String>,
    pub liked: HashSet<String>,
    pub playlist_id: Option<String>,
    pub playlist_cover: Option<String>,
    pub offset: u32,
    pub more: bool,
    /// 歌单还有后续页时，自动续取任务是否在途（独立于首屏 `busy`，
    /// 续取期间不清空列表、不显示骨架屏）。
    pub more_busy: bool,
    /// 接口给出的歌单真实总数（已按服务端实际 ID 条数收敛）。
    pub total: u64,
    pub matching_path: Option<std::path::PathBuf>,
    pub quality: usize,
}
#[derive(Clone)]
pub enum Request {
    Search(String),
    Song(String),
    Match(Box<crate::backend::Track>),
    Intelligence(String, String),
    Featured(bool),
    Playlist(String, u32),
    Album(String),
    Artist(String),
    Daily,
    MyPlaylists,
    Liked,
    Login,
    Logout,
    Like(String, bool),
    Quality(usize),
}
#[derive(Clone)]
pub struct Client {
    random_order: Arc<Mutex<crate::play_order::RandomOrder>>,
    history: Arc<Mutex<Vec<View>>>,
    lyric_attempts: Arc<Mutex<HashMap<std::path::PathBuf, std::time::Instant>>>,
    lyric_gate: Arc<tokio::sync::Mutex<()>>,
    lyric_seq: Arc<AtomicU64>,
    featured_cache: Arc<Mutex<HashMap<bool, (std::time::Instant, View)>>>,
    provider: Arc<NeteaseProvider>,
    view: Arc<Mutex<View>>,
    seq: Arc<AtomicU64>,
    play_seq: Arc<AtomicU64>,
    auth_seq: Arc<AtomicU64>,
    auth_lock: Arc<tokio::sync::Mutex<()>>,
    loader: Arc<
        tokio::sync::Mutex<
            Option<
                OnlineTrackLoader<
                    reimuplayer::music::online_playback::DynProviderShim,
                    HttpAudioFetcher,
                >,
            >,
        >,
    >,
    backend: Backend,
}
fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Runtime::new().expect("network runtime"))
}

/// 把续取到的一页拼到已加载曲目尾部（按 ID 去重）。
/// 对齐参考产物 `merge_playlist_page`：分页边界可能重叠，不能无脑 extend。
fn append_unique_tracks(tracks: &mut Vec<Track>, page: Vec<Track>) -> usize {
    let mut seen: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
    let mut added = 0;
    for track in page {
        if seen.insert(track.id.clone()) {
            tracks.push(track);
            added += 1;
        }
    }
    added
}

/// 播放队列是否正好等于这张歌单追加前的完整前缀。
/// 只有满足才延长队列，避免浏览另一张歌单时把曲目误接入当前队列。
fn queue_matches_prefix(queue: &[Track], tracks: &[Track], before: usize) -> bool {
    !queue.is_empty()
        && queue.len() == before
        && queue.iter().zip(tracks.iter()).all(|(a, b)| a.id == b.id)
}

/// 还有未取曲目：按接口真实总数判断；本页零新增时停止，
/// 否则 offset 不动会反复拿同一页（参考产物 PHASE19 §4 的防御）。
fn playlist_has_more(total: u64, loaded: usize, grown: bool) -> bool {
    grown && total > loaded as u64
}
impl Client {
    pub fn new(backend: Backend) -> Self {
        let provider = NeteaseProvider::new().with_quality(QualityCeiling::ExtraHigh);
        let this = Self {
            random_order: Arc::default(),
            history: Arc::new(Mutex::new(Vec::new())),
            lyric_attempts: Arc::new(Mutex::new(HashMap::new())),
            lyric_gate: Arc::new(tokio::sync::Mutex::new(())),
            lyric_seq: Arc::new(AtomicU64::new(0)),
            featured_cache: Arc::new(Mutex::new(HashMap::new())),
            provider: Arc::new(provider),
            view: Arc::new(Mutex::new(View {
                account: "未登录".into(),
                title: "网易云音乐".into(),
                quality: 2,
                ..Default::default()
            })),
            seq: Arc::new(AtomicU64::new(0)),
            play_seq: Arc::new(AtomicU64::new(0)),
            auth_seq: Arc::new(AtomicU64::new(0)),
            auth_lock: Arc::new(tokio::sync::Mutex::new(())),
            loader: Arc::new(tokio::sync::Mutex::new(None)),
            backend,
        };
        #[cfg(not(test))]
        this.restore_session();
        this
    }
    fn accept_login(&self, state: LoginState, token: u64, invalidate: bool) -> Result<(), String> {
        if token != self.auth_seq.load(Ordering::SeqCst) {
            return Err("登录操作已取消".into());
        }
        if !matches!(&state,LoginState::LoggedIn{user_id:Some(id),..}if !id.is_empty()) {
            return Err("登录会话未能取得账号资料，请重新扫码确认。".into());
        }
        let note = if let Some(cookie) = self.provider.session_cookie() {
            match crate::session_store::save(&cookie) {
                Ok(()) => "登录会话已在本机加密保存",
                Err(_) => "当前已登录，但本机保存失败，重启后需重新登录",
            }
        } else {
            "当前已登录，未获得可保存的会话"
        };
        if invalidate {
            self.history.lock().unwrap().clear();
            self.seq.fetch_add(1, Ordering::SeqCst);
            self.featured_cache.lock().unwrap().clear();
        }
        let mut v = self.view.lock().unwrap();
        v.account = state.to_string();
        v.logged_in = true;
        v.auth_revision += 1;
        v.session_note = note.into();
        v.qr = None;
        v.error = None;
        if invalidate {
            v.busy = false;
            v.can_back = false;
            v.resource_key.clear();
            v.tracks.clear();
            v.playlists.clear();
            v.liked.clear();
            v.more = false;
            v.more_busy = false;
            v.total = 0;
            v.offset = 0;
            v.content_revision += 1;
        }
        Ok(())
    }
    #[cfg(not(test))]
    fn restore_session(&self) {
        let this = self.clone();
        let token = this.auth_seq.load(Ordering::SeqCst);
        runtime().spawn(async move {
            let _guard = this.auth_lock.lock().await;
            if token != this.auth_seq.load(Ordering::SeqCst) {
                return;
            }
            let Some(cookie) = crate::session_store::load() else {
                return;
            };
            this.view.lock().unwrap().account = "正在恢复登录…".into();
            let result = this.provider.login_cookie(&cookie).await;
            if token != this.auth_seq.load(Ordering::SeqCst) {
                return;
            }
            match result {
                Ok(state)
                    if matches!(
                        state,
                        LoginState::LoggedIn {
                            user_id: Some(_),
                            ..
                        }
                    ) =>
                {
                    let _ = this.accept_login(state, token, true);
                }
                Ok(_) => {
                    let _ = crate::session_store::clear();
                    let mut v = this.view.lock().unwrap();
                    v.account = "登录已过期，请重新扫码".into();
                    v.logged_in = false;
                }
                Err(_) => {
                    let mut v = this.view.lock().unwrap();
                    v.account = "暂时无法验证登录".into();
                    v.session_note = "本机会话已保留，网络恢复后点击刷新重试".into();
                }
            }
        });
    }
    pub fn lookup_lyrics(&self, local: crate::backend::Track, force: bool) {
        {
            let mut attempts = self.lyric_attempts.lock().unwrap();
            if !force
                && attempts
                    .get(&local.path)
                    .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(300))
            {
                return;
            }
            attempts.retain(|_, t| t.elapsed() < std::time::Duration::from_secs(300));
            if attempts.len() >= 128 {
                attempts.clear();
            }
            attempts.insert(local.path.clone(), std::time::Instant::now());
        }
        let token = self.lyric_seq.fetch_add(1, Ordering::SeqCst) + 1;
        self.backend.send(Command::LyricsUpdate {
            path: local.path.clone(),
            lyrics: None,
            message: "正在在线匹配同步歌词…".into(),
        });
        let this = self.clone();
        runtime().spawn(async move {
            let _guard = this.lyric_gate.lock().await;
            if this
                .backend
                .snapshot()
                .current_track()
                .is_none_or(|t| t.path != local.path)
            {
                this.lyric_attempts.lock().unwrap().remove(&local.path);
                return;
            }
            if token != this.lyric_seq.load(Ordering::SeqCst) {
                return;
            }
            let result = crate::lyrics_online::resolve(&this.provider, &local).await;
            if token != this.lyric_seq.load(Ordering::SeqCst) {
                return;
            }
            let (lyrics, message) = match result {
                Ok((lyrics, source)) => {
                    let saved = crate::lyrics_online::save(&local, &lyrics, &source);
                    let message = if saved.is_ok() {
                        format!("歌词来源：{source} · 已缓存")
                    } else {
                        format!("歌词来源：{source} · 缓存写入失败")
                    };
                    (Some(lyrics), message)
                }
                Err(e) => (None, e),
            };
            this.backend.send(Command::LyricsUpdate {
                path: local.path,
                lyrics,
                message,
            });
        });
    }
    pub fn apply_match(&self, path: std::path::PathBuf, track: Track) {
        self.lyric_seq.fetch_add(1, Ordering::SeqCst);
        let this = self.clone();
        this.view.lock().unwrap().playback = "正在应用封面与歌词…".into();
        runtime().spawn(async move {
            let local = this
                .backend
                .snapshot()
                .tracks
                .iter()
                .find(|t| t.path == path)
                .cloned();
            let result = crate::lyrics_online::selected(&this.provider, &track).await;
            let result = match (result, local.as_ref()) {
                (Err(_), Some(t)) => crate::lyrics_online::fallback_selected(&track, t)
                    .await
                    .map(|l| (l, "LRCLIB".to_string())),
                (Ok(l), _) => Ok((l, "网易云音乐".into())),
                (Err(e), _) => Err(e),
            };
            let (lyrics, message) = match result {
                Ok((l, source)) => {
                    if let Some(local) = &local {
                        let _ = crate::lyrics_online::save(local, &l, &source);
                    }
                    (Some(l), format!("已应用封面与同步歌词 · {source}"))
                }
                Err(e) => (None, format!("已应用封面；{e}")),
            };
            this.backend.send(Command::Enrich {
                path: path.clone(),
                cover: track.cover_url,
                lyrics: lyrics.clone(),
            });
            this.backend.send(Command::LyricsUpdate {
                path,
                lyrics,
                message: message.clone(),
            });
            this.view.lock().unwrap().playback = message;
        });
    }
    pub fn snapshot(&self) -> View {
        self.view.lock().unwrap().clone()
    }
    pub fn open_link(&self, text: &str) {
        use reimuplayer::music::link::{parse_share, ShareKind, ShareRef};
        match parse_share(text) {
            Some(ShareRef::Resolved { kind, id }) => self.request(match kind {
                ShareKind::Song => Request::Song(id),
                ShareKind::Album => Request::Album(id),
                ShareKind::Playlist => Request::Playlist(id, 0),
            }),
            Some(ShareRef::ShortLink(_)) => {
                self.view.lock().unwrap().error =
                    Some("请粘贴展开后的网易云歌曲、专辑或歌单完整链接".into())
            }
            _ => {
                self.view.lock().unwrap().error =
                    Some("请输入歌单 ID，或网易云歌曲、专辑、歌单的完整链接".into())
            }
        }
    }
    pub fn cancel_play(&self) {
        self.play_seq.fetch_add(1, Ordering::SeqCst);
        self.view.lock().unwrap().playback.clear();
    }
    pub fn reset_random(&self) {
        *self.random_order.lock().unwrap() = Default::default();
    }
    pub fn play(&self, track: Track) {
        self.reset_random();
        {
            let mut v = self.view.lock().unwrap();
            v.queue = if v.tracks.iter().any(|t| t.id == track.id) {
                v.tracks.clone()
            } else {
                vec![track.clone()]
            };
            v.queue_index = v.queue.iter().position(|t| t.id == track.id).unwrap_or(0);
        }
        self.start(track);
    }
    fn prepare_play_all(&self, shuffle: bool) -> Option<Track> {
        let mut v = self.view.lock().unwrap();
        if v.tracks.is_empty() {
            return None;
        }
        v.queue = v.tracks.clone();
        v.queue_index = if shuffle {
            rand::random_range(0..v.queue.len())
        } else {
            0
        };
        Some(v.queue[v.queue_index].clone())
    }
    pub fn play_all(&self, shuffle: bool) {
        if let Some(track) = self.prepare_play_all(shuffle) {
            self.reset_random();
            self.backend
                .send(Command::Mode(if shuffle { 3 } else { 0 }));
            self.start(track);
        }
    }
    pub fn step(&self, previous: bool, natural: bool, repeat: u8) {
        let track = {
            let mut v = self.view.lock().unwrap();
            let next = if repeat == 3 {
                self.random_order
                    .lock()
                    .unwrap()
                    .step(Some(v.queue_index), v.queue.len(), previous)
            } else if previous {
                crate::backend::previous_index(Some(v.queue_index), v.queue.len())
            } else {
                crate::backend::next_index(Some(v.queue_index), v.queue.len(), repeat, !natural)
            };
            match next {
                Some(i) => {
                    v.queue_index = i;
                    v.queue.get(i).cloned()
                }
                None => None,
            }
        };
        if let Some(track) = track {
            self.start(track);
        }
    }
    pub fn queue_play(&self, track: Track) {
        {
            let mut v = self.view.lock().unwrap();
            if let Some(i) = v.queue.iter().position(|t| t.id == track.id) {
                v.queue_index = i;
            }
        }
        self.start(track);
    }
    fn start(&self, track: Track) {
        let this = self.clone();
        let token = this.play_seq.fetch_add(1, Ordering::SeqCst) + 1;
        this.view.lock().unwrap().playback = format!("正在加载 {}…", track.title);
        runtime().spawn(async move {
            let result: Result<(), String> = async {
                let mut slot = this.loader.lock().await;
                if token != this.play_seq.load(Ordering::SeqCst) {
                    return Ok(());
                }
                if slot.is_none() {
                    *slot = Some(
                        OnlineTrackLoader::new(
                            reimuplayer::music::online_playback::DynProviderShim::new(
                                this.provider.clone(),
                            ),
                            HttpAudioFetcher::new().map_err(|e| e.to_string())?,
                        )
                        .with_temp_dir(
                            crate::app_paths::data_dir()
                                .join(format!("online-{}", std::process::id())),
                        )
                        .with_streaming(false),
                    );
                }
                let loader = slot.as_mut().unwrap();
                let ready = loader.prepare(&track.id).await.map_err(|e| e.to_string())?;
                let lyric = this.provider.lyrics(&track.id).await.ok();
                if token != this.play_seq.load(Ordering::SeqCst) {
                    return Ok(());
                }
                loader.set_active(Some(ready.path.clone()));
                this.backend.send(Command::Online {
                    path: ready.path,
                    track,
                    lyrics: lyric,
                });
                Ok(())
            }
            .await;
            if token == this.play_seq.load(Ordering::SeqCst) {
                let mut v = this.view.lock().unwrap();
                v.playback = match result {
                    Ok(()) => String::new(),
                    Err(e) => format!("无法播放：{e}"),
                };
            }
        });
    }
    /// 打开一张云歌单：首屏 200 首，随后按页串行自动续取到完整。
    /// 对齐参考产物（PHASE19/20 + 最新 CHANGELOG §4）的行为：首屏替换、
    /// 续取追加（按 ID 去重）、每次只续一页且间隔 750ms、与滚动位置无关、
    /// 已加载曲目可先行播放、队列随追加一起延长、失败不清空已加载曲目。
    fn load_playlist(&self, id: String) {
        let this = self.clone();
        let token = this.seq.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut v = this.view.lock().unwrap();
            v.busy = true;
            v.error = None;
            v.playlist_cover = v
                .playlists
                .iter()
                .find(|p| p.id == id)
                .and_then(|p| p.cover_url.clone());
            v.tracks.clear();
            v.playlists.clear();
            v.playlist_id = None;
            v.matching_path = None;
            v.more = false;
            v.more_busy = false;
            v.total = 0;
            v.offset = 0;
            v.title = "歌单曲目".into();
            v.resource_key = format!("playlist:{id}:0");
        }
        this.load_playlist_from(id, 0, token, false);
    }

    /// 自动续取中断后，由「继续加载」从当前已取条数接着取。
    pub fn resume_playlist(&self) {
        let (id, offset, allowed) = {
            let v = self.view.lock().unwrap();
            (
                v.playlist_id.clone(),
                v.offset,
                v.more && !v.more_busy && !v.busy,
            )
        };
        if !allowed {
            return;
        }
        let Some(id) = id else { return };
        self.load_playlist_from(id, offset, self.seq.load(Ordering::SeqCst), true);
    }

    /// 串行拉取歌单页。`token` 是 `seq` 快照：任何新的用户请求都会递增
    /// `seq`，在下一页之前取消这条续取链，过期响应不会写回。
    fn load_playlist_from(&self, id: String, start_offset: u32, token: u64, append_only: bool) {
        let this = self.clone();
        let key = format!("playlist:{id}:0");
        runtime().spawn(async move {
            let mut offset = start_offset;
            let mut first = !append_only;
            loop {
                if token != this.seq.load(Ordering::SeqCst) {
                    return;
                }
                let page = match this.provider.playlist(&id, offset, PLAYLIST_PAGE).await {
                    Ok(p) => p,
                    Err(e) => {
                        let mut v = this.view.lock().unwrap();
                        if v.resource_key != key {
                            return;
                        }
                        if first {
                            v.busy = false;
                            v.error = Some(e.to_string());
                        } else {
                            // 续取失败不清空已加载曲目，只停下并保留「继续加载」入口。
                            v.more_busy = false;
                            v.error = Some(format!("歌单续取中断，可点「继续加载」重试：{e}"));
                        }
                        return;
                    }
                };
                if token != this.seq.load(Ordering::SeqCst) {
                    return;
                }
                let page_name = page.name;
                let page_total = page.total;
                let page_tracks = page.tracks;
                let (loaded, more) = {
                    let mut v = this.view.lock().unwrap();
                    if v.resource_key != key {
                        return;
                    }
                    let before = v.tracks.len();
                    if first {
                        v.tracks = page_tracks;
                        v.title = page_name.unwrap_or_else(|| "歌单".into());
                        v.playlist_id = Some(id.clone());
                        v.total = page_total.unwrap_or(0);
                        v.busy = false;
                        v.content_revision += 1;
                    } else {
                        append_unique_tracks(&mut v.tracks, page_tracks);
                        // 队列正好是这张歌单追加前的完整前缀时一起延长，
                        // 否则「列表 1000 首、队列 200 首」会在第 200 首停播。
                        if queue_matches_prefix(&v.queue, &v.tracks, before) {
                            let extra: Vec<Track> = v.tracks[before..].to_vec();
                            v.queue.extend(extra);
                        }
                        if let Some(total) = page_total {
                            v.total = total;
                        }
                    }
                    let loaded = v.tracks.len();
                    let more = playlist_has_more(v.total, loaded, loaded > before);
                    v.offset = loaded as u32;
                    v.more = more;
                    v.more_busy = more;
                    first = false;
                    (loaded, more)
                };
                if !more {
                    return;
                }
                offset = loaded as u32;
                tokio::time::sleep(PLAYLIST_PREFETCH_INTERVAL).await;
                if token != this.seq.load(Ordering::SeqCst) {
                    let mut v = this.view.lock().unwrap();
                    if v.resource_key == key {
                        v.more_busy = false;
                    }
                    return;
                }
            }
        });
    }

    pub fn set_filter(&self, filter: String) {
        self.view.lock().unwrap().filter = filter;
    }
    pub fn back(&self) -> Option<String> {
        let mut history = self.history.lock().unwrap();
        let previous = history.pop()?;
        self.seq.fetch_add(1, Ordering::SeqCst);
        let mut v = self.view.lock().unwrap();
        v.tracks = previous.tracks;
        v.playlists = previous.playlists;
        v.title = previous.title;
        v.resource_key = previous.resource_key;
        v.playlist_id = previous.playlist_id;
        v.playlist_cover = previous.playlist_cover;
        v.offset = previous.offset;
        v.total = previous.total;
        v.more = previous.more;
        v.matching_path = previous.matching_path;
        v.filter = previous.filter;
        v.busy = false;
        v.more_busy = false;
        v.error = None;
        v.can_back = !history.is_empty();
        v.content_revision += 1;
        Some(v.filter.clone())
    }
    fn remember_navigation(&self, detail: bool) {
        let mut history = self.history.lock().unwrap();
        let mut v = self.view.lock().unwrap();
        if detail && !v.resource_key.is_empty() {
            if history.len() >= 8 {
                history.remove(0);
            }
            history.push(View {
                resource_key: v.resource_key.clone(),
                tracks: v.tracks.clone(),
                playlists: v.playlists.clone(),
                title: v.title.clone(),
                playlist_id: v.playlist_id.clone(),
                playlist_cover: v.playlist_cover.clone(),
                offset: v.offset,
                total: v.total,
                more: v.more,
                matching_path: v.matching_path.clone(),
                filter: v.filter.clone(),
                ..Default::default()
            });
        } else if !detail {
            history.clear();
        }
        v.can_back = !history.is_empty();
        v.filter.clear();
        if !detail {
            v.playlist_cover = None;
        }
    }
    pub fn request(&self, req: Request) {
        if !matches!(
            &req,
            Request::Quality(_) | Request::Login | Request::Logout | Request::Like(..)
        ) {
            self.remember_navigation(matches!(
                &req,
                Request::Playlist(..)
                    | Request::Album(_)
                    | Request::Artist(_)
                    | Request::Song(_)
                    | Request::Intelligence(..)
            ));
        }
        if let Request::Playlist(id, _) = &req {
            self.load_playlist(id.clone());
            return;
        }
        if let Request::Quality(i) = req {
            self.provider.set_quality(QualityCeiling::ALL[i.min(3)]);
            self.view.lock().unwrap().quality = i.min(3);
            return;
        }
        if matches!(req, Request::Login | Request::Logout) {
            self.auth(req);
            return;
        }
        if let Request::Like(id, like) = req {
            let this = self.clone();
            runtime().spawn(async move {
                match this.provider.like_song(&id, like).await {
                    Ok(()) => {
                        let mut v = this.view.lock().unwrap();
                        if like {
                            v.liked.insert(id);
                        } else {
                            v.liked.remove(&id);
                        }
                    }
                    Err(e) => this.view.lock().unwrap().error = Some(e.to_string()),
                }
            });
            return;
        }
        let featured = if let Request::Featured(charts) = &req {
            Some(*charts)
        } else {
            None
        };
        let resource_key = match &req {
            Request::Featured(charts) => format!("featured:{charts}"),
            Request::Search(q) => format!("search:{}", q.trim()),
            Request::Song(id) => format!("song:{id}"),
            Request::Playlist(id, offset) => format!("playlist:{id}:{offset}"),
            Request::Album(id) => format!("album:{id}"),
            Request::Artist(id) => format!("artist:{id}"),
            Request::MyPlaylists => "my-playlists".into(),
            Request::Liked => "liked".into(),
            Request::Daily => "daily".into(),
            Request::Intelligence(id, list) => format!("intelligence:{id}:{list}"),
            Request::Match(local) => format!("match:{}", local.path.display()),
            _ => String::new(),
        };
        if let Some(charts) = featured {
            let cached = self
                .featured_cache
                .lock()
                .unwrap()
                .get(&charts)
                .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(120))
                .map(|(_, v)| v.clone());
            if let Some(cached) = cached {
                self.seq.fetch_add(1, Ordering::SeqCst);
                let mut v = self.view.lock().unwrap();
                if v.resource_key != resource_key
                    || v.tracks != cached.tracks
                    || v.playlists != cached.playlists
                {
                    v.tracks = cached.tracks;
                    v.playlists = cached.playlists;
                    v.title = cached.title;
                    v.playlist_id = None;
                    v.offset = 0;
                    v.more = false;
                    v.more_busy = false;
                    v.total = 0;
                    v.matching_path = None;
                    v.content_revision += 1;
                }
                v.resource_key = resource_key;
                v.busy = false;
                v.error = None;
                return;
            }
        }
        {
            let v = self.view.lock().unwrap();
            if v.busy && v.resource_key == resource_key {
                return;
            }
        }
        let this = self.clone();
        let is_liked = matches!(req, Request::Liked);
        let token = this.seq.fetch_add(1, Ordering::SeqCst) + 1;
        {
            let mut v = this.view.lock().unwrap();
            v.busy = true;
            v.error = None;
            if v.resource_key != resource_key {
                v.tracks.clear();
                v.playlists.clear();
                v.playlist_id = None;
                v.matching_path = None;
                v.more = false;
                v.more_busy = false;
                v.total = 0;
                v.title = match &req {
                    Request::MyPlaylists => "我的云歌单",
                    Request::Liked => "我喜欢的音乐",
                    Request::Daily => "每日推荐",
                    Request::Search(_) => "搜索结果",
                    Request::Song(_) => "歌曲详情",
                    Request::Featured(true) => "排行榜",
                    Request::Featured(false) => "推荐歌单",
                    Request::Playlist(..) => "歌单曲目",
                    Request::Album(_) => "专辑曲目",
                    Request::Artist(_) => "艺人曲目",
                    Request::Match(_) => "本地歌曲匹配",
                    Request::Intelligence(..) => "心动推荐",
                    _ => "网易云音乐",
                }
                .into();
            }
            v.resource_key = resource_key;
        }
        runtime().spawn(async move {
            let mut next = View::default();
            let result: Result<(), String> = async {
                let private =
                    matches!(&req, Request::MyPlaylists | Request::Liked | Request::Daily);
                let _guard = if private {
                    Some(this.auth_lock.lock().await)
                } else {
                    None
                };
                if private && !this.view.lock().unwrap().logged_in {
                    let state = this
                        .provider
                        .login_status()
                        .await
                        .map_err(|e| e.to_string())?;
                    this.accept_login(state, this.auth_seq.load(Ordering::SeqCst), false)?;
                }
                match req {
                    Request::Song(id) => {
                        next.title = "歌曲详情".into();
                        next.tracks = this
                            .provider
                            .song_details(&[id])
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Match(local) => {
                        next.title = "本地歌曲匹配 · 请选择正确版本".into();
                        next.matching_path = Some(local.path.clone());
                        next.tracks =
                            crate::lyrics_online::candidates(&this.provider, &local).await?;
                    }
                    Request::Intelligence(song, list) => {
                        next.title = "心动推荐".into();
                        next.tracks = this
                            .provider
                            .intelligence_list(&song, &list, &song, 20)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Search(q) => {
                        next.title = format!("搜索 · {q}");
                        next.tracks = this
                            .provider
                            .search_songs(q.trim(), 30)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Featured(charts) => {
                        next.title = if charts { "排行榜" } else { "推荐歌单" }.into();
                        next.playlists = this
                            .provider
                            .featured_playlists(
                                if charts {
                                    FeaturedKind::Toplists
                                } else {
                                    FeaturedKind::Recommended
                                },
                                30,
                            )
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    // 歌单由 load_playlist 独立处理（首屏 + 自动续取追加），
                    // 不经过这里的「整页替换」分支。
                    Request::Album(id) => {
                        next.title = "专辑曲目".into();
                        next.tracks = this
                            .provider
                            .album_songs(&id)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Artist(id) => {
                        next.title = "艺人热门歌曲".into();
                        next.tracks = this
                            .provider
                            .artist_songs(&id, 50)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Daily => {
                        next.title = "每日推荐".into();
                        next.tracks = this
                            .provider
                            .daily_songs()
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::MyPlaylists => {
                        next.title = "我的云歌单".into();
                        next.playlists = this
                            .provider
                            .user_playlists(100)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    Request::Liked => {
                        next.title = "我喜欢的音乐".into();
                        let ids = this
                            .provider
                            .liked_song_ids()
                            .await
                            .map_err(|e| e.to_string())?;
                        next.liked = ids.iter().cloned().collect();
                        // 不再截断到前 100 首：按 200 个 ID 一片串行取完全部详情，
                        // 对齐参考产物 SYNC_DETAILS_CHUNK 的分片方式。
                        for chunk in ids.chunks(LIKED_DETAILS_CHUNK) {
                            if token != this.seq.load(Ordering::SeqCst) {
                                break;
                            }
                            match this.provider.song_details(chunk).await {
                                Ok(tracks) => next.tracks.extend(tracks),
                                Err(e) => {
                                    // 单片失败保留已取曲目，不把整个列表判为失败。
                                    next.error = Some(format!("喜欢列表部分曲目加载失败：{e}"));
                                    break;
                                }
                            }
                        }
                    }
                    _ => {}
                }
                Ok(())
            }
            .await;
            if token == this.seq.load(Ordering::SeqCst) {
                let mut v = this.view.lock().unwrap();
                if token != this.seq.load(Ordering::SeqCst) {
                    return;
                }
                v.busy = false;
                match result {
                    Ok(()) => {
                        if v.tracks != next.tracks
                            || v.playlists != next.playlists
                            || v.title != next.title
                            || v.offset != next.offset
                        {
                            v.content_revision += 1;
                        }
                        v.tracks = next.tracks;
                        v.playlists = next.playlists;
                        v.title = next.title;
                        v.more = next.more;
                        v.more_busy = next.more_busy;
                        v.total = next.total;
                        v.playlist_id = next.playlist_id;
                        v.offset = next.offset;
                        v.matching_path = next.matching_path;
                        v.error = next.error;
                        if is_liked {
                            v.liked = next.liked;
                        }
                        if let Some(charts) = featured {
                            this.featured_cache.lock().unwrap().insert(
                                charts,
                                (
                                    std::time::Instant::now(),
                                    View {
                                        tracks: v.tracks.clone(),
                                        playlists: v.playlists.clone(),
                                        title: v.title.clone(),
                                        ..Default::default()
                                    },
                                ),
                            );
                        }
                    }
                    Err(e) => v.error = Some(e),
                }
            }
        });
    }
    fn auth(&self, req: Request) {
        let this = self.clone();
        let token = this.auth_seq.fetch_add(1, Ordering::SeqCst) + 1;
        runtime().spawn(async move {
            if matches!(req, Request::Logout) {
                this.seq.fetch_add(1, Ordering::SeqCst);
                let _auth = this.auth_lock.lock().await;
                this.history.lock().unwrap().clear();
                let removed = crate::session_store::clear();
                let result = this.provider.logout().await;
                let mut v = this.view.lock().unwrap();
                v.account = "未登录".into();
                v.logged_in = false;
                v.can_back = false;
                v.auth_revision += 1;
                v.session_note = if removed.is_ok() {
                    "本机登录会话已清除".into()
                } else {
                    "未能删除本机会话，请检查文件权限".into()
                };
                v.qr = None;
                v.liked.clear();
                v.tracks.clear();
                v.playlists.clear();
                v.more = false;
                v.more_busy = false;
                v.total = 0;
                v.offset = 0;
                v.busy = false;
                v.error = None;
                v.title = "登录后查看云端音乐".into();
                if let Err(e) = result {
                    v.error = Some(e.to_string())
                }
                return;
            }
            this.view.lock().unwrap().account = "正在获取登录二维码…".into();
            let qr = match this.provider.qr_login_start().await {
                Ok(q) => q,
                Err(e) => {
                    this.view.lock().unwrap().error = Some(e.to_string());
                    return;
                }
            };
            if token != this.auth_seq.load(Ordering::SeqCst) {
                return;
            }
            let code = match qrcode::QrCode::new(qr.qr_url.as_bytes()) {
                Ok(c) => c,
                Err(_) => return,
            };
            let svg = code
                .render::<qrcode::render::svg::Color>()
                .min_dimensions(200, 200)
                .build();
            {
                let mut v = this.view.lock().unwrap();
                v.qr = Some(format!(
                    "data:image/svg+xml;base64,{}",
                    STANDARD.encode(svg)
                ));
                v.account = "请使用网易云音乐扫码".into();
            }
            for _ in 0..90 {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                if token != this.auth_seq.load(Ordering::SeqCst) {
                    return;
                }
                let _auth = this.auth_lock.lock().await;
                if token != this.auth_seq.load(Ordering::SeqCst) {
                    return;
                }
                match this.provider.qr_login_poll(&qr.key).await {
                    Ok(state) => {
                        if token != this.auth_seq.load(Ordering::SeqCst) {
                            return;
                        }
                        if matches!(state, LoginState::LoggedIn { .. }) {
                            let confirmed = this.provider.login_status().await;
                            if token != this.auth_seq.load(Ordering::SeqCst) {
                                return;
                            }
                            match confirmed {
                                Ok(verified) => {
                                    if let Err(e) = this.accept_login(verified, token, true) {
                                        let mut v = this.view.lock().unwrap();
                                        v.account = "登录资料确认失败".into();
                                        v.qr = None;
                                        v.error = Some(e);
                                    }
                                }
                                Err(e) => {
                                    let mut v = this.view.lock().unwrap();
                                    v.account = "登录资料确认失败，请重试".into();
                                    v.qr = None;
                                    v.error = Some(e.to_string());
                                }
                            }
                            return;
                        }
                        let done =
                            matches!(state, LoginState::LoggedIn { .. } | LoginState::QrExpired);
                        let mut v = this.view.lock().unwrap();
                        v.account = state.to_string();
                        if done {
                            v.qr = None;
                            return;
                        }
                    }
                    Err(e) => {
                        this.view.lock().unwrap().error = Some(e.to_string());
                        return;
                    }
                }
            }
            let mut v = this.view.lock().unwrap();
            v.qr = None;
            v.account = "二维码已超时，请重新获取".into();
        });
    }
}

#[cfg(test)]
mod stability_tests {
    use super::*;
    #[test]
    fn play_all_uses_complete_loaded_playlist_and_first_track_for_ordered_mode() {
        let c = Client::new(Backend::test_stub());
        assert!(c.prepare_play_all(false).is_none());
        {
            let mut v = c.view.lock().unwrap();
            v.tracks = (0..200)
                .map(|i| Track {
                    id: i.to_string(),
                    ..Default::default()
                })
                .collect();
            v.filter = "does not reduce play-all scope".into();
        }
        assert_eq!(c.prepare_play_all(false).unwrap().id, "0");
        assert_eq!(c.snapshot().queue.len(), 200);
        let picked = c.prepare_play_all(true).unwrap();
        let v = c.snapshot();
        assert_eq!(v.queue.len(), 200);
        assert_eq!(v.queue[v.queue_index].id, picked.id);
    }
    #[test]
    fn nested_back_restores_content_and_filter_without_replacing_account() {
        let c = Client::new(Backend::test_stub());
        {
            let mut v = c.view.lock().unwrap();
            v.title = "推荐歌单".into();
            v.resource_key = "featured:false".into();
            v.filter = "QA filter".into();
            v.logged_in = true;
            v.account = "QA account".into();
        }
        c.remember_navigation(true);
        {
            let mut v = c.view.lock().unwrap();
            v.title = "QA playlist".into();
            v.resource_key = "playlist:1:0".into();
        }
        c.remember_navigation(true);
        {
            let mut v = c.view.lock().unwrap();
            v.title = "QA album".into();
            v.resource_key = "album:2".into();
        }
        c.back().unwrap();
        assert_eq!(c.snapshot().title, "QA playlist");
        assert!(c.snapshot().can_back);
        assert_eq!(c.back().as_deref(), Some("QA filter"));
        let v = c.snapshot();
        assert_eq!(v.title, "推荐歌单");
        assert_eq!(v.account, "QA account");
        assert!(v.logged_in && !v.can_back);
        assert!(c.back().is_none());
    }
    #[test]
    fn authenticated_session_requires_profile_and_invalidates_old_private_errors() {
        let client = Client::new(Backend::test_stub());
        assert!(client
            .accept_login(
                LoginState::LoggedIn {
                    nickname: None,
                    user_id: None
                },
                0,
                true
            )
            .is_err());
        assert!(!client.snapshot().logged_in);
        {
            let mut v = client.view.lock().unwrap();
            v.error = Some("该功能需要登录".into());
            v.qr = Some("QA QR".into());
            v.busy = true;
            v.resource_key = "my-playlists".into();
        }
        client
            .accept_login(
                LoginState::LoggedIn {
                    nickname: Some("QA".into()),
                    user_id: Some("123".into()),
                },
                0,
                true,
            )
            .unwrap();
        let v = client.snapshot();
        assert!(v.logged_in);
        assert_eq!(v.auth_revision, 1);
        assert!(v.error.is_none() && v.qr.is_none() && !v.busy);
        assert!(v.resource_key.is_empty());
        client.auth_seq.fetch_add(1, Ordering::SeqCst);
        assert!(client
            .accept_login(
                LoginState::LoggedIn {
                    nickname: None,
                    user_id: Some("456".into())
                },
                0,
                true
            )
            .is_err());
        assert_eq!(client.snapshot().auth_revision, 1);
    }
    #[test]
    fn recommendation_cache_preserves_account_queue_and_content_revision() {
        let client = Client::new(Backend::test_stub());
        let list = PlaylistSummary {
            provider: client.provider.id(),
            id: "unit-playlist".into(),
            name: "cached".into(),
            cover_url: None,
            track_count: None,
            play_count: None,
            description: None,
        };
        client.featured_cache.lock().unwrap().insert(
            false,
            (
                std::time::Instant::now(),
                View {
                    title: "推荐歌单".into(),
                    playlists: vec![list],
                    ..Default::default()
                },
            ),
        );
        {
            let mut v = client.view.lock().unwrap();
            v.account = "signed-in fixture".into();
            v.quality = 3;
            v.queue = vec![Track::default()];
        }
        client.request(Request::Featured(false));
        let first = client.snapshot();
        assert_eq!(first.content_revision, 1);
        assert_eq!(first.account, "signed-in fixture");
        assert_eq!(first.quality, 3);
        assert_eq!(first.queue.len(), 1);
        client.request(Request::Featured(false));
        assert!(client.snapshot() == first);
    }
    #[test]
    fn repeated_pending_recommendation_does_not_restart_request() {
        let client = Client::new(Backend::test_stub());
        {
            let mut v = client.view.lock().unwrap();
            v.busy = true;
            v.resource_key = "featured:false".into();
        }
        client.seq.store(7, Ordering::SeqCst);
        client.request(Request::Featured(false));
        assert_eq!(client.seq.load(Ordering::SeqCst), 7);
        assert!(client.snapshot().busy);
    }

    fn track(id: &str) -> Track {
        Track {
            id: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn playlist_page_constants_match_reference_build() {
        // Provider 快照的 MAX_PLAYLIST_LIMIT、参考产物 PLAYLIST_PAGE /
        // SYNC_DETAILS_CHUNK / 750ms 续取间隔，全部对齐，不另起一套阈值。
        assert_eq!(PLAYLIST_PAGE, 200);
        assert_eq!(LIKED_DETAILS_CHUNK, 200);
        assert_eq!(
            PLAYLIST_PREFETCH_INTERVAL,
            std::time::Duration::from_millis(750)
        );
    }

    #[test]
    fn playlist_continuation_appends_unique_tracks_and_extends_queue() {
        let mut tracks = vec![track("a"), track("b")];
        let queue = tracks.clone();
        let before = tracks.len();
        assert_eq!(
            append_unique_tracks(&mut tracks, vec![track("b"), track("c")]),
            1
        );
        assert_eq!(
            tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        assert!(queue_matches_prefix(&queue, &tracks, before));
        // 队列不是这张歌单的前缀时不得延长（浏览另一张歌单时不串队列）
        assert!(!queue_matches_prefix(&[track("x")], &tracks, before));
        assert!(!queue_matches_prefix(&queue, &tracks, before + 1));
    }

    #[test]
    fn playlist_continuation_stops_at_total_or_on_empty_page() {
        assert!(playlist_has_more(9826, 200, true));
        assert!(!playlist_has_more(200, 200, true));
        // 本页零新增必须停下，否则 offset 不动会反复拿同一页
        assert!(!playlist_has_more(9826, 200, false));
        assert!(!playlist_has_more(0, 0, true));
    }

    #[test]
    fn playlist_continuation_loads_a_thousand_tracks_without_a_100_cap() {
        let total = 1000usize;
        let mut tracks: Vec<Track> = Vec::new();
        let mut pages = 0;
        loop {
            let offset = tracks.len();
            let page: Vec<Track> = (offset..(offset + PLAYLIST_PAGE as usize).min(total))
                .map(|i| track(&i.to_string()))
                .collect();
            let before = tracks.len();
            append_unique_tracks(&mut tracks, page);
            let more = playlist_has_more(total as u64, tracks.len(), tracks.len() > before);
            pages += 1;
            assert!(pages < 20, "续取没有收敛");
            if !more {
                break;
            }
        }
        assert_eq!(tracks.len(), total);
        assert!(pages > 1);
    }

    #[test]
    fn liked_details_chunks_cover_every_id_without_a_100_cap() {
        let ids: Vec<String> = (0..1001).map(|i| i.to_string()).collect();
        let mut loaded = 0;
        for chunk in ids.chunks(LIKED_DETAILS_CHUNK) {
            assert!(chunk.len() <= LIKED_DETAILS_CHUNK);
            loaded += chunk.len();
        }
        assert_eq!(loaded, ids.len());
    }
}
