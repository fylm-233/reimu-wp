#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod app_paths;
mod backend;
mod cover_cache;
mod folder_scan;
mod library_store;
mod lyrics_online;
mod media_assets;
mod online;
mod online_ui;
mod play_order;
mod preferences;
mod session_store;
#[cfg(windows)]
mod windows_shell;
use backend::{clock, Backend, Command, Snapshot};
use dioxus::prelude::*;
use preferences::CloseAction;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Cloud,
    Library,
    Favorites,
    Queue,
    Settings,
}
#[derive(Clone, Copy)]
struct State {
    library_source: Signal<usize>,
    online: Signal<online::Client>,
    cloud: Signal<online::View>,
    backend: Signal<Backend>,
    snapshot: Signal<Snapshot>,
    page: Signal<Page>,
    tab: Signal<usize>,
    query: Signal<String>,
    local_scope: Signal<Option<(usize, String)>>,
    favorites: Signal<HashSet<String>>,
    storage_error: Signal<Option<String>>,
    expanded: Signal<bool>,
    reduced: Signal<bool>,
    lyric_mode: Signal<usize>,
    accent: Signal<usize>,
    close_action: Signal<CloseAction>,
    hide_requested: Signal<bool>,
}
impl State {
    fn send(self, command: Command) {
        if matches!(command, Command::Repeat | Command::Mode(_)) {
            self.online.read().reset_random();
        }
        let current = (self.snapshot)();
        if current
            .current_track()
            .and_then(|t| t.online_id.as_ref())
            .is_some()
        {
            match command {
                Command::Next => {
                    self.online.read().step(false, false, current.repeat);
                    return;
                }
                Command::SkipPrevious => {
                    self.online.read().step(true, false, current.repeat);
                    return;
                }
                Command::Previous if current.position <= 3.0 => {
                    self.online.read().step(true, false, current.repeat);
                    return;
                }
                Command::Previous => {
                    self.backend.read().send(Command::Seek(0.0));
                    return;
                }
                _ => {}
            }
        }
        if matches!(
            command,
            Command::Select(_)
                | Command::PlayLocal { .. }
                | Command::Next
                | Command::Previous
                | Command::SkipPrevious
        ) {
            self.online.read().cancel_play();
        }
        self.backend.read().send(command);
    }
    fn favorite(mut self, path: String) {
        let mut next = self.favorites.read().clone();
        if !next.remove(&path) {
            next.insert(path);
        }
        match preferences::write_json(&app_paths::data_dir().join("favorites.json"), &next) {
            Ok(()) => self.favorites.set(next),
            Err(e) => self.storage_error.set(Some(format!(
                "收藏未保存，请检查目录写入权限和磁盘空间：{e}"
            ))),
        }
    }
}
fn main() {
    #[cfg(feature = "test-fixtures")]
    if std::env::args().any(|a| a == "--smoke-audio") {
        let backend = Backend::spawn();
        std::thread::sleep(std::time::Duration::from_secs(2));
        backend.send(Command::Select(0));
        std::thread::sleep(std::time::Duration::from_secs(2));
        let s = backend.snapshot();
        println!(
            "playing={} position={:.2} duration={:.2} tracks={} error={:?}",
            s.playing,
            s.position,
            s.duration,
            s.tracks.len(),
            s.error
        );
        assert!(s.playing && s.position > 0.2 && s.duration > 30.0 && s.error.is_none());
        backend.send(Command::Toggle);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!backend.snapshot().playing);
        println!("AUDIO_SMOKE_PASS");
        return;
    }
    #[cfg(windows)]
    if !windows_shell::instance::start() {
        return;
    }
    let compact = std::env::args().any(|a| a == "--compact");
    let test_window = std::env::args().any(|a| a == "--test-window");
    let (w, h) = if compact {
        (420.0, 860.0)
    } else {
        (1380.0, 920.0)
    };
    let window = dioxus::desktop::WindowBuilder::new()
        .with_title("Reimu / music")
        .with_visible(!test_window)
        .with_inner_size(dioxus::desktop::LogicalSize::new(w, h))
        .with_min_inner_size(dioxus::desktop::LogicalSize::new(360.0, 600.0));
    #[cfg(windows)]
    let window = {
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        window.with_decorations(false).with_undecorated_shadow(true)
    };
    let mut config = dioxus::desktop::Config::new()
        .with_window(window)
        .with_menu(None)
        .with_background_color((14, 16, 17, 255))
        .with_on_window(move |window, _| window.set_visible(!test_window))
        .with_data_directory(app_paths::data_dir().join(if test_window {
            format!("webview-test-{}", std::process::id())
        } else {
            "webview".into()
        }));
    config = cover_cache::install(config);
    #[cfg(target_os = "windows")]
    if std::env::args().any(|a| a == "--inspect") {
        config = config.with_windows_browser_args(
            "--remote-debugging-port=9237 --remote-debugging-address=127.0.0.1",
        );
    }
    dioxus::LaunchBuilder::desktop()
        .with_cfg(config)
        .launch(App);
}

#[component]
fn App() -> Element {
    let library_source = use_signal(|| 0usize);
    let backend = use_signal(Backend::spawn);
    let online = use_signal(move || online::Client::new(backend.read().clone()));
    let cloud = use_signal(online::View::default);
    let snapshot = use_signal(move || backend.read().snapshot());
    let page = use_signal(|| Page::Library);
    let tab = use_signal(|| 0usize);
    let query = use_signal(String::new);
    let local_scope = use_signal(|| None);
    let favorites = use_signal(|| {
        std::fs::read(app_paths::data_dir().join("favorites.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    });
    let expanded = use_signal(|| false);
    let prefs = use_hook(preferences::load);
    let mut storage_error = use_signal(|| None::<String>);
    let reduced = use_signal(move || prefs.reduced);
    let lyric_mode = use_signal(move || prefs.lyric_mode);
    let accent = use_signal(move || prefs.accent);
    let close_action = use_signal(move || prefs.close_action);
    let hide_requested = use_signal(|| false);
    let settings = use_memo(move || {
        let snap = snapshot.read();
        preferences::Preferences {
            close_action: close_action(),
            volume: snap.volume,
            repeat: snap.repeat,
            accent: accent(),
            reduced: reduced(),
            lyric_mode: lyric_mode(),
        }
    });
    let mut last_saved = use_signal(move || prefs);
    use_effect(move || {
        let next = settings();
        if next != *last_saved.peek() {
            match preferences::save(&next) {
                Ok(()) => last_saved.set(next),
                Err(e) => storage_error.set(Some(format!("设置未保存：{e}"))),
            }
        }
    });
    let mut s = use_context_provider(|| State {
        library_source,
        online,
        cloud,
        backend,
        snapshot,
        page,
        tab,
        query,
        local_scope,
        favorites,
        storage_error,
        close_action,
        hide_requested,
        expanded,
        reduced,
        lyric_mode,
        accent,
    });
    let mut last_motion = use_signal(String::new);
    let mut was_expanded = use_signal(|| false);
    use_effect(move || {
        let key = format!(
            "{}-{}-{}-{}-{}-{}",
            (s.page)() as u8,
            (s.library_source)(),
            (s.tab)(),
            (s.expanded)(),
            s.snapshot
                .read()
                .tracks
                .iter()
                .filter(|t| t.online_id.is_none())
                .count(),
            (s.query)()
        );
        let returning = *was_expanded.peek() && !(s.expanded)();
        was_expanded.set((s.expanded)());
        let reduced = (s.reduced)();
        if *last_motion.peek() != key {
            last_motion.set(key);
            if !reduced {
                if returning {
                    document::eval("window.reimuReplay=true");
                }
                document::eval(include_str!("../assets/motion.js"));
            }
        }
        if reduced {
            document::eval("document.querySelectorAll('.workspace,.now-overlay').forEach(root=>root.getAnimations({subtree:true}).filter(a=>a.id==='wp-turnstile').forEach(a=>a.cancel()))");
        }
    });
    use_effect(move || {
        let _ = (s.page)();
        let _ = (s.library_source)();
        document::eval(
            "document.querySelector('.workspace')?.scrollTo({top:0,behavior:'instant'})",
        );
    });
    use_effect(move || {
        let snap = (s.snapshot)();
        if snap.lyrics.is_none() {
            if let Some(local) = snap.current_track().filter(|t| t.online_id.is_none()) {
                s.online.read().lookup_lyrics(local.clone(), false);
            }
        }
    });
    let mut last_auth = use_signal(|| 0u64);
    use_effect(move || {
        let cloud = (s.cloud)();
        if cloud.auth_revision != *last_auth.peek() {
            last_auth.set(cloud.auth_revision);
            if cloud.logged_in && (s.page)() == Page::Library && (s.library_source)() > 0 {
                s.online.read().request(if (s.library_source)() == 1 {
                    online::Request::MyPlaylists
                } else {
                    online::Request::Liked
                });
            }
        }
    });
    use_future(move || async move {
        let mut advanced = None;
        loop {
            let online_next = s.online.read().snapshot();
            if *s.cloud.peek() != online_next {
                s.cloud.set(online_next);
            }
            let next = s.backend.read().snapshot();
            if next.ended {
                if let Some(id) = next.current_track().and_then(|t| t.online_id.clone()) {
                    if advanced.as_ref() != Some(&id) {
                        advanced = Some(id);
                        s.online.read().step(false, true, next.repeat);
                    }
                }
            } else {
                advanced = None;
            }
            if *s.snapshot.peek() != next {
                s.snapshot.set(next);
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
    });
    #[cfg(windows)]
    let shell = windows_shell::use_shell(s, settings);
    #[cfg(not(windows))]
    let shell: Element = rsx! {};
    let motion = if (s.reduced)() { "reduced" } else { "" };
    let accent = ["mint", "orange", "blue"][(s.accent)()];
    rsx! {
        style { {include_str!("../assets/app.css")} }
        div { class: "app {motion} {accent}",
            {shell}
            Sidebar {}
            main { class: "workspace", "data-page":format!("{}",(s.page)() as u8),
                header { class: "topbar",
                    div { class: "breadcrumb", "你的音乐，随时随地。" }
                    label { class: "search-box", Icon { name: "search" }
                        input { aria_label: "搜索曲库", placeholder: "搜索当前页面",disabled:(s.page)()==Page::Settings, value: "{s.query}",
                            oninput: move |e| { let value=e.value();s.query.set(value.clone());if (s.page)()==Page::Cloud||((s.page)()==Page::Library&&(s.library_source)()>0){s.online.read().set_filter(value);} }
                        }
                        if !(s.query)().is_empty() {
                            button { class: "icon-button", aria_label: "清除搜索", onclick: move |_| {s.query.set(String::new());s.online.read().set_filter(String::new());}, Icon { name: "close" } }
                        }
                    }
                    button { class: "import-button", disabled:s.snapshot.read().scanning, aria_label:"添加音乐文件夹", onclick: move |_| import_folder(s), Icon { name: "add" } span { "添加文件夹" } }
                }
                div { class: "page-heading", p { class: "eyebrow", "REIMU / MUSIC" }
                    h1 { match (s.page)() { Page::Cloud => "发现", Page::Library => "音乐库", Page::Favorites => "我的收藏", Page::Queue => "播放队列", Page::Settings => "设置" } }
                }
                if let Some(status)=s.snapshot.read().scan_status.clone(){p {class:"scan-status",role:"status","{status}"}}
                if (s.page)() == Page::Cloud { online_ui::Cloud {} } else if (s.page)() == Page::Settings { Settings {} }
                else if (s.page)() == Page::Queue { Queue { full: true } }
                else { Library {} }
            }
            aside { class: "right-pane", NowPanel {rail:true} }
            PlayerBar {}
            nav { class: "mobile-nav", aria_label: "底部导航",
                NavButton { page: Page::Library, label: "音乐库", icon: "library" }
                NavButton { page: Page::Cloud, label: "发现", icon: "music" }
                NavButton { page: Page::Favorites, label: "收藏", icon: "heart" }
                NavButton { page: Page::Queue, label: "队列", icon: "queue" }
                NavButton { page: Page::Settings, label: "设置", icon: "settings" }
            }
            if (s.expanded)() {
                div { class: "now-overlay", role: "dialog", aria_modal: "true", aria_label: "正在播放",
                    button { class: "overlay-close icon-button", aria_label: "收起正在播放", onclick: move |_| s.expanded.set(false), Icon { name: "down" } }
                    div { class: "now-overlay-inner", NowPanel {} Queue { full: false } }
                }
            }
            if (s.page)() != Page::Cloud && !(s.cloud)().playback.is_empty() {
                div { class: "network-notice", role: "status", "{s.cloud.read().playback}" }
            }
            if let Some(error) = (s.storage_error)() {
                div { class: "error-toast", role: "alert", span { "{error}" }
                    button { class: "icon-button", aria_label: "关闭提示", onclick: move |_| s.storage_error.set(None), Icon { name: "close" } }
                }
            } else if let Some(error) = (s.snapshot)().error {
                div { class: "error-toast", role: "alert", span { "{error}" }
                    button { class: "icon-button", aria_label: "关闭提示", onclick: move |_| s.send(Command::Dismiss), Icon { name: "close" } }
                }
            }
        }
    }
}
fn import_music(s: State) {
    spawn(async move {
        if let Some(files) = rfd::AsyncFileDialog::new()
            .set_title("添加到音乐库")
            .add_filter("音频", &["mp3", "flac", "wav", "ogg"])
            .pick_files()
            .await
        {
            s.send(Command::Import(
                files.into_iter().map(|f| f.path().to_path_buf()).collect(),
            ));
        }
    });
}
fn import_folder(s: State) {
    spawn(async move {
        if let Some(folder) = rfd::AsyncFileDialog::new()
            .set_title("选择音乐文件夹（包含子文件夹）")
            .pick_folder()
            .await
        {
            s.backend.read().scan_folder(folder.path().to_path_buf());
        }
    });
}
#[component]
fn Sidebar() -> Element {
    let s = use_context::<State>();
    rsx! {
        aside { class: "sidebar",
            div { class: "brand", span { class: "brand-mark", "r" } span { "reimu" } }
            p { class: "nav-caption", "聆听" }
            nav { aria_label: "主导航",
                NavButton { page: Page::Library, label: "音乐库", icon: "library" }
                NavButton { page: Page::Cloud, label: "发现", icon: "music" }
                NavButton { page: Page::Favorites, label: "本地收藏", icon: "heart" }
                NavButton { page: Page::Queue, label: "播放队列", icon: "queue" }
            }
            div { class: "sidebar-note", span { class: "live-dot" } "属于你的声音。" }
            div { class: "sidebar-bottom",
                NavButton { page: Page::Settings, label: "设置", icon: "settings" }
                p { "{s.snapshot.read().tracks.iter().filter(|t|t.online_id.is_none()).count()} 首歌曲 · 本地曲库" }
            }
        }
    }
}
#[component]
fn NavButton(page: Page, label: &'static str, icon: &'static str) -> Element {
    let mut s = use_context::<State>();
    let active = if (s.page)() == page { "active" } else { "" };
    rsx! { button { class: "nav-item {active}", aria_current: if active.is_empty() { "false" } else { "page" },
            onclick: move |_| {
     s.page.set(page); s.query.set(String::new()); s.local_scope.set(None);s.tab.set(0);
     if page==Page::Cloud {s.online.read().request(online::Request::Featured(false));}
     if page==Page::Library && (s.library_source)()>0 {s.online.read().request(if (s.library_source)()==1 {online::Request::MyPlaylists}else{online::Request::Liked});}
    }, Icon { name: icon } span { "{label}" }
        } }
}
#[component]
fn LibrarySources() -> Element {
    let mut s = use_context::<State>();
    rsx! { nav { class: "library-sources", role:"tablist", aria_label: "音乐库来源",
        for (i,label) in ["本地音乐", "我的云歌单", "我喜欢的音乐"].iter().enumerate() {
            button { role:"tab",aria_selected:format!("{}",(s.library_source)()==i),class: if (s.library_source)()==i {"selected"} else {""},
                onclick: move |_| {
                    s.local_scope.set(None);
                    s.library_source.set(i);
                    s.query.set(String::new());
                    if i>0 {s.online.read().request(if i==1 {online::Request::MyPlaylists}else{online::Request::Liked});}
                }, "{label}"
            }
        }
    }}
}
#[component]
fn Library() -> Element {
    let mut s = use_context::<State>();
    let mut local_page = use_signal(|| 0usize);
    let mut visible_start = use_signal(|| 0usize);
    let mut row_height = use_signal(|| 60usize);
    use_effect(move || {
        let _ = ((s.query)(), (s.tab)(), (s.page)(), (s.library_source)());
        local_page.set(0);
        visible_start.set(0);
    });
    use_effect(move || {
        let _ = (
            (s.query)(),
            (s.tab)(),
            (s.library_source)(),
            (s.snapshot)().tracks.len(),
        );
        document::eval(include_str!("../assets/playlist-motion.js"));
    });
    let cloud_source = (s.page)() == Page::Library && (s.library_source)() > 0;
    let snap = (s.snapshot)();
    let favorite_page = (s.page)() == Page::Favorites;
    let indices: Vec<_> = snap
        .filtered(&(s.query)())
        .into_iter()
        .filter(|&i| snap.tracks[i].online_id.is_none())
        .filter(|&i| {
            s.local_scope.read().as_ref().is_none_or(|(kind, name)| {
                if *kind == 1 {
                    snap.tracks[i].album == *name
                } else {
                    snap.tracks[i].artist == *name
                }
            })
        })
        .filter(|&i| {
            !favorite_page
                || s.favorites
                    .read()
                    .contains(&snap.tracks[i].path.to_string_lossy().to_string())
        })
        .collect();
    let tab = (s.tab)();
    let featured = snap
        .featured
        .and_then(|i| snap.tracks.get(i).map(|t| (i, t.clone())));
    let show_hero = !favorite_page && (s.query)().is_empty() && tab == 0 && featured.is_some();
    let mut groups = Vec::new();
    let mut seen_groups = std::collections::HashSet::new();
    for &i in indices.iter().filter(|_| tab > 0) {
        let t = &snap.tracks[i];
        let name = if tab == 1 {
            t.album.clone()
        } else {
            t.artist.clone()
        };
        if seen_groups.insert(name.clone()) {
            groups.push((name, i));
        }
    }
    let total = if tab == 0 {
        indices.len()
    } else {
        groups.len()
    };
    let start = local_page().min(total.div_ceil(50).saturating_sub(1)) * 50;
    let virtual_start = visible_start().min(indices.len().saturating_sub(1));
    let virtual_end = (virtual_start + 40).min(indices.len());
    let row_px = row_height();
    let resource = format!(
        "local-{favorite_page}-{tab}-{:?}-{}",
        (s.local_scope)(),
        (s.query)()
    );
    rsx! {
      div { class: "library-view",
        if !favorite_page { LibrarySources {} }
        if cloud_source {online_ui::CloudResults {library:true}} else {
        div {class:"library-refresh",button {disabled:snap.scanning,onclick:move |_|s.backend.read().refresh_roots(),"刷新新增"} span {"优先显示缓存 · 后台检查音乐目录"}}
        nav { class: "pivot", role:"tablist", aria_label: "曲库分类",
            for (i, title) in ["歌曲", "专辑", "艺人"].iter().enumerate() {
                button { role:"tab",aria_selected:format!("{}",tab==i),class: if tab == i { "selected" } else { "" }, onclick: move |_| {s.local_scope.set(None);s.tab.set(i);}, "{title}" }
            }
        }
        if let Some((kind,name))=(s.local_scope)(){div {class:"scope-navigation",button {class:"toggle",onclick:move |_|{s.local_scope.set(None);s.query.set(String::new());s.tab.set(kind);},"← 返回上一层"} span {"{name}"}}}
        div { class: "library-body",
            if show_hero {
              if let Some((featured_index,featured_track))=featured {
                section { class: "hero",
                    div { class: "hero-copy", p { class: "eyebrow", "从你的本地歌单中，偶遇一首好歌" }
                        h2 { "{featured_track.title}" }
                        p { class: "hero-description", "{featured_track.artist}" }
                        button { class: "primary", "data-track-path":featured_track.path.to_string_lossy().to_string(), onclick: move |_| s.send(Command::Select(featured_index)), Icon { name: "play" } "播放这首" }
                        span { class: "hero-footnote", "{featured_track.album}" }
                    }
                    div { class: "hero-art",
                        if let Some(source)=featured_track.remote_cover { img {class:"featured-cover",src:source,alt:format!("{} 的封面",featured_track.title)} }
                        else { Cover {art:0,large:true} }
                    }
                }
              }
            }
            div { class: "section-line",
                h2 { if favorite_page { "喜欢的声音" } else if !(s.query)().is_empty() { "搜索结果" } else { "全部音乐" } }
                div {class:"local-list-actions",span { "{indices.len()} 首歌曲" }
                if tab==0 {button {class:"toggle",disabled:indices.is_empty(),onclick:{let indices=indices.clone();move |_|s.send(Command::PlayLocal{indices:indices.clone(),shuffle:true})},Icon {name:"shuffle"} "随机播放全部"}
                button {class:"primary",disabled:indices.is_empty(),onclick:{let indices=indices.clone();move |_|s.send(Command::PlayLocal{indices:indices.clone(),shuffle:false})},Icon {name:"play"} "播放全部"}}}
            }
            if indices.is_empty() {
                div { class: "empty-state", Icon { name: "music" }
                    h3 { if favorite_page { "把喜欢的歌留在这里" } else if (s.query)().is_empty() { "把你的音乐带进来" } else { "还没有找到这首歌" } }
                    p { if favorite_page { "点击歌曲旁的爱心，即可加入收藏。" } else if (s.query)().is_empty() { "加入本地歌曲，建立属于你的歌单。" } else { "试试其他关键词，或导入你的本地音乐。" } }
                    if !favorite_page && (s.query)().is_empty() {button {class:"primary",onclick:move |_|import_folder(s),"扫描音乐文件夹"}}
                }
            } else if tab == 0 {
                div { class: "track-table",
                    div { class: "table-head", span { "#" } span { "歌曲 / 艺人" } span { class: "album-col", "专辑" } span { "时长" } span {} }
                    div {class:"virtual-tracks local-virtual","data-count":"{indices.len()}","data-resource":"{resource}",
                        input {class:"virtual-offset",r#type:"hidden",oninput:move |e|{if let Some((start,height))=e.value().split_once(','){if let (Ok(start),Ok(height))=(start.parse(),height.parse()){visible_start.set(start);row_height.set(height);}}}}
                        div {class:"virtual-spacer",style:"height:{virtual_start*row_px}px"}
                        for (row,i) in indices.iter().copied().enumerate().skip(virtual_start).take(40){TrackRow {key:"{i}",index:i,row,compact:false}}
                        div {class:"virtual-spacer",style:"height:{indices.len().saturating_sub(virtual_end)*row_px}px"}
                    }
                }
            } else {
                div { class: "album-grid",
                    for (name, i) in groups.into_iter().skip(start).take(50) {
                        button { class: "album-card", onclick: { let name = name.clone(); move |_| { s.local_scope.set(Some((tab,name.clone())));s.query.set(String::new());s.tab.set(0); } },
                            Cover { art: snap.tracks[i].art, large: true }
                            h3 { "{name}" } p { if tab == 1 { "{snap.tracks[i].artist}" } else { "浏览艺人曲目" } }
                        }
                    }
                }
            }
            if tab>0 {Pagination {page:local_page,total}}
            p { class: "library-footer", "音乐在这里，故事继续。" }
        }
        }
      }
    }
}
#[component]
fn Pagination(mut page: Signal<usize>, total: usize) -> Element {
    let pages = total.div_ceil(50);
    let current = page().min(pages.saturating_sub(1));
    if pages <= 1 {
        return rsx! {};
    }
    rsx! {nav {class:"pagination",aria_label:"曲库分页",
        button {disabled:current==0,onclick:move |_|page.set(current.saturating_sub(1)),"上一页"}
        span {"第 {current+1} / {pages} 页 · 共 {total} 项"}
        button {disabled:current+1>=pages,onclick:move |_|page.set(current+1),"下一页"}
    }}
}
#[component]
fn TrackRow(index: usize, row: usize, compact: bool) -> Element {
    let s = use_context::<State>();
    let snap = (s.snapshot)();
    let Some(track) = snap.tracks.get(index).cloned() else {
        return rsx! {};
    };
    let path = track.path.to_string_lossy().to_string();
    let favorite = s.favorites.read().contains(&path);
    let selected = snap.current == Some(index);
    let active = if selected { "playing-row" } else { "" };
    let compact = if compact { "compact-row" } else { "" };
    rsx! {
        div { class: "track-row {active} {compact}", "data-song":path.clone(),"data-row":"{row}",style: "--row:{row.min(12)}",
            button { class: "track-main", disabled: track.unavailable, aria_label: "播放 {track.title}", onclick: move |_| s.send(Command::Select(index)),
                span { class: "track-number", if selected && snap.playing { Icon { name: "equalizer" } } else { "{row + 1:02}" } }
                if let Some(src)=track.remote_cover.clone().or_else(||if selected {snap.cover.clone()} else {None}) {
                    img { class:"track-art", src:src, alt:"" }
                } else { Cover { art: track.art, large: false } }
                span { class: "track-info", strong { "{track.title}" } small { "{track.artist}" if track.unavailable {" · 设备离线"} } }
            }
            span { class: "album-col", "{track.album}" }
            span { class: "track-duration", "{clock(track.duration)}" }
            button { class: if favorite { "icon-button favorite" } else { "icon-button" }, aria_label: if favorite { "取消收藏" } else { "收藏歌曲" },
                onclick: move |_| s.favorite(path.clone()), Icon { name: if favorite { "heart-filled" } else { "heart" } }
            }
        }
    }
}
#[component]
fn Queue(full: bool) -> Element {
    let s = use_context::<State>();
    let page = use_signal(|| 0usize);
    let snap = (s.snapshot)();
    let query = (s.query)().trim().to_lowercase();
    if snap
        .current_track()
        .and_then(|t| t.online_id.as_ref())
        .is_some()
    {
        let cloud = (s.cloud)();
        let items: Vec<_> = cloud
            .queue
            .into_iter()
            .enumerate()
            .filter(|(_, t)| {
                format!(
                    "{} {} {}",
                    t.title,
                    t.artists.join(" "),
                    t.album.as_deref().unwrap_or_default()
                )
                .to_lowercase()
                .contains(&query)
            })
            .collect();
        let start = page().min(items.len().div_ceil(50).saturating_sub(1)) * 50;
        let total = items.len();
        return rsx! { section {class:"queue-section",
            div {class:"section-line",h2 {"在线播放队列"} span {"{total} 首"}}
            for (i,t) in items.into_iter().skip(start).take(50){button {class:if i==cloud.queue_index{"online-queue-row active"}else{"online-queue-row"},onclick:move |_|s.online.read().queue_play(t.clone()),"{i+1}. {t.title}"}}
            Pagination {page,total}
        }};
    }
    let local_items: Vec<_> = (if snap.local_queue.is_empty() {
        snap.filtered(&query)
    } else {
        snap.local_queue
            .iter()
            .copied()
            .filter(|&i| {
                snap.tracks.get(i).is_some_and(|t| {
                    format!("{} {} {}", t.title, t.artist, t.album)
                        .to_lowercase()
                        .contains(&query)
                })
            })
            .collect()
    })
    .into_iter()
    .filter(|&i| snap.tracks[i].online_id.is_none())
    .collect();
    let total = local_items.len();
    let start = page().min(total.div_ceil(50).saturating_sub(1)) * 50;
    rsx! {
        section { class: "queue-section",
            div { class: "section-line", h2 { "接下来" } span { "{total} 首" } }
            if snap.tracks.is_empty() { p { class: "muted", "导入音乐后，从这里开始播放。" } }
            for i in local_items.into_iter().skip(start).take(50) { TrackRow { index: i, row: i, compact: !full } }
            Pagination {page,total}
            p { class: "muted queue-note", "点击曲目立即播放 · 播完后按顺序继续" }
        }
    }
}
#[component]
fn NowPanel(#[props(default = false)] rail: bool) -> Element {
    let s = use_context::<State>();
    let snap = (s.snapshot)();
    let track = snap.current_track().cloned();
    let art = track.as_ref().map(|t| t.art).unwrap_or(0);
    rsx! {
        section { class: "now-panel", "data-song-id":track.as_ref().and_then(|t|t.online_id.clone()).unwrap_or_default(),
            div { class: "section-line", p { class: "eyebrow", "NOW PLAYING" } span { class: "status-dot" } }
            if rail {div {class:"rail-art",if let Some(source)=snap.cover.clone(){img {src:source,alt:"当前歌曲封面"}}else{Cover {art,large:true}}}}
            else {ArtworkLyrics { art }}
            p { class: "now-album", {track.as_ref().map(|t| t.album.as_str()).unwrap_or("给自己一点音乐的时间")} }
            h2 { {track.as_ref().map(|t| t.title.as_str()).unwrap_or("准备好聆听。")} }
            p { class: "now-artist", {track.as_ref().map(|t| t.artist.as_str()).unwrap_or("选择一首歌，开始聆听")} }
            if let Some(local)=track.clone().filter(|t|t.online_id.is_none()) {
                div {class:"lyric-actions",
                    button {class:"match-button",onclick:{let local=local.clone();move |_|{let mut s=s;s.page.set(Page::Cloud);s.online.read().request(online::Request::Match(Box::new(local.clone())));}},"选择网易云版本"}
                    button {class:"match-button lyric-retry",disabled:snap.lyric_status.as_deref().is_some_and(|m|m.starts_with("正在")),onclick:move |_|s.online.read().lookup_lyrics(local.clone(),true),"重新匹配歌词"}
                }
            }
            if rail {InlineLyrics {}} else {ProgressControl {} Transport { large: true }}
            div { class: "now-details", span { if snap.playing { "正在播放" } else { "等待聆听" } } span { if track.as_ref().and_then(|t|t.online_id.as_ref()).is_some() { "网易云音乐" } else if track.is_some() { "本地音频" } else { "REIMU" } } }
            if !rail {div { class: "listening-note", span { class: "note-line" } p { "好的音乐，" br {} "值得认真听。" } }}
        }
    }
}

#[component]
fn LyricWords(lyrics: std::sync::Arc<reimuplayer::music::lyrics::Lyrics>, index: usize) -> Element {
    let s = use_context::<State>();
    let (original, translation) = preferences::words(&lyrics, index, (s.lyric_mode)());
    rsx! {span {class:"lyric-original","{original}"} if let Some(t)=translation {span {class:"lyric-translation","{t}"}}}
}
#[component]
fn InlineLyrics() -> Element {
    let s = use_context::<State>();
    let snap = (s.snapshot)();
    let active = snap
        .lyrics
        .as_ref()
        .and_then(|l| l.line_at(std::time::Duration::from_secs_f64(snap.position.max(0.))));
    let mut previous = use_signal(|| None::<(Option<usize>, Option<usize>, usize)>);
    use_effect(move || {
        let live = (s.snapshot)();
        let active = live
            .lyrics
            .as_ref()
            .and_then(|l| l.line_at(std::time::Duration::from_secs_f64(live.position.max(0.))));
        let key = (live.current, active, (s.lyric_mode)());
        if *previous.peek() != Some(key) {
            previous.set(Some(key));
            document::eval("document.querySelectorAll('.inline-lyrics .lyric-active').forEach(e=>{const p=e.parentElement;p.scrollTo({top:p.scrollTop+e.getBoundingClientRect().top-p.getBoundingClientRect().top-p.clientHeight/2+e.clientHeight/2,behavior:matchMedia('(prefers-reduced-motion: reduce)').matches||document.querySelector('.app.reduced')?'instant':'smooth'})})");
        }
    });
    rsx! {section {class:"inline-lyrics",aria_label:"同步歌词",
        p {class:"lyric-status",role:"status",{snap.lyric_status.as_deref().unwrap_or(if snap.lyrics.is_some(){"同步歌词"}else{"选择歌曲后自动匹配歌词"})}}
        div {class:"inline-lyric-scroll",
            if let Some(lyrics)=snap.lyrics.as_ref().filter(|l|!l.is_empty()) {
                for(i,line)in lyrics.lines.iter().enumerate(){button {class:if active==Some(i){"lyric-line lyric-active"}else{"lyric-line"},onclick:{let ms=line.start_ms;move |_|s.send(Command::Seek(ms as f64/1000.))},LyricWords {lyrics:lyrics.clone(),index:i}}}
            }else{div {class:"lyric-empty",p {"等待这首歌的文字。"}}}
        }
    }}
}
#[component]
fn ArtworkLyrics(art: usize) -> Element {
    let s = use_context::<State>();
    let mut flipped = use_signal(|| false);
    let snap = (s.snapshot)();
    let lines = snap
        .lyrics
        .as_ref()
        .map(|l| l.lines.clone())
        .unwrap_or_default();
    let active = snap
        .lyrics
        .as_ref()
        .and_then(|l| l.line_at(std::time::Duration::from_secs_f64(snap.position.max(0.0))));
    let mut last_scroll = use_signal(|| None::<(Option<usize>, Option<usize>, bool, usize)>);
    use_effect(move || {
        let live = (s.snapshot)();
        let line = live
            .lyrics
            .as_ref()
            .and_then(|l| l.line_at(std::time::Duration::from_secs_f64(live.position.max(0.0))));
        let key = (live.current, line, flipped(), (s.lyric_mode)());
        if *last_scroll.peek() == Some(key) {
            return;
        }
        last_scroll.set(Some(key));
        if flipped() {
            document::eval("document.querySelectorAll('.lyrics-face .lyric-active').forEach(e=>{const p=e.parentElement;p.scrollTo({top:p.scrollTop+e.getBoundingClientRect().top-p.getBoundingClientRect().top-p.clientHeight/2+e.clientHeight/2,behavior:matchMedia('(prefers-reduced-motion: reduce)').matches||document.querySelector('.app.reduced')?'instant':'smooth'})})");
        }
    });
    let class = if flipped() {
        "artwork-flip flipped"
    } else {
        "artwork-flip"
    };
    rsx! {
        div { class: "artwork-stage",
            div { class,
                button { class: "cover-face", aria_label: "点击封面查看歌词", tabindex: if flipped() { "-1" } else { "0" },
                    onclick: move |_| flipped.set(true),
                    if let Some(source) = snap.cover { img { src: source, alt: "当前歌曲封面" } }
                    else { Cover { art, large: true } }
                    span { class: "cover-hint", "点击封面 · 查看歌词" }
                }
                section { class: "lyrics-face", aria_label: "同步歌词", "inert": if flipped() { None } else { Some("") },
                    button { class: "lyrics-back", onclick: move |_| flipped.set(false), "← 返回封面" }
                    div { class: "lyric-scroll",
                        if lines.is_empty() {
                            div { class: "lyric-empty", h3 { "让旋律说话" } p { {snap.lyric_status.as_deref().unwrap_or("暂无匹配歌词")} } small { "可在歌曲旁放置同名 .lrc 文件" } }
                        } else {
                            for (i, line) in lines.into_iter().enumerate() {
                                button { class: if active == Some(i) { "lyric-line lyric-active" } else { "lyric-line" },
                                    onclick: move |_| s.send(Command::Seek(line.start_ms as f64 / 1000.0)), if let Some(lyrics)=snap.lyrics.clone(){LyricWords {lyrics,index:i}} }
                            }
                        }
                    }
                }
            }
        }
    }
}
#[component]
fn ProgressControl() -> Element {
    let s = use_context::<State>();
    let snap = (s.snapshot)();
    let percent = if snap.duration > 0.0 {
        snap.position / snap.duration * 100.0
    } else {
        0.0
    };
    rsx! {
        div { class: "progress-control",
            input { class: "seek", aria_label: "播放进度", r#type: "range", min: "0", max: "{snap.duration.max(1.0)}", step: "0.1",
                disabled: snap.current.is_none(), value: "{snap.position}", style: "--progress:{percent}%",
                oninput: move |e| if let Ok(v) = e.value().parse() { s.send(Command::Seek(v)); }
            }
            div { class: "time-labels", span { "{clock(snap.position)}" } span { "{clock(snap.duration)}" } }
        }
    }
}
#[component]
fn Transport(large: bool) -> Element {
    let s = use_context::<State>();
    let snap = (s.snapshot)();
    let repeat = ["顺序播放", "列表循环", "单曲循环", "随机播放"][snap.repeat as usize];
    let repeat_class = if snap.repeat > 0 { "enabled" } else { "" };
    let size = if large { "large" } else { "small" };
    rsx! {
        div { class: "transport {size}",
            button { class: "icon-button repeat {repeat_class}", title: "{repeat}", aria_label: "{repeat}", onclick: move |_| s.send(Command::Repeat),
                Icon { name: if snap.repeat==3 {"shuffle"}else if snap.repeat==0{"order"}else{"repeat"} } if snap.repeat == 2 { span { class: "repeat-one", "1" } }
                span {class:"repeat-caption","{repeat}"}
            }
            button { class: "icon-button", aria_label: "上一首", onclick: move |_| s.send(Command::Previous), Icon { name: "previous" } }
            button { class: "play-button", aria_label: if snap.playing { "暂停" } else { "播放" }, onclick: move |_| s.send(Command::Toggle), Icon { name: if snap.playing { "pause" } else { "play" } } }
            button { class: "icon-button", aria_label: "下一首", onclick: move |_| s.send(Command::Next), Icon { name: "next" } }
            button { class: "icon-button", aria_label: "打开播放队列", onclick: move |_| { let mut s = s; s.page.set(Page::Queue); s.expanded.set(false); }, Icon { name: "queue" } }
        }
    }
}
#[component]
fn PlayerBar() -> Element {
    let mut s = use_context::<State>();
    let snap = (s.snapshot)();
    let track = snap.current_track();
    rsx! {
        footer { class: "player-bar",
            button { class: "mini-track", aria_label: "展开正在播放", onclick: move |_| s.expanded.set(true),
                if let Some(src)=snap.cover.clone() { img { class:"track-art", src:src,alt:"" } }
                else { Cover { art: track.map(|t| t.art).unwrap_or(0), large: false } }
                span { strong { {track.map(|t| t.title.as_str()).unwrap_or("还没有开始播放")} }
                    small { {track.map(|t| t.artist.as_str()).unwrap_or("让音乐陪你一会儿")} }
                }
            }
            div { class: "bar-center", Transport { large: false } ProgressControl {} }
            div { class: "volume-control", Icon { name: "volume" }
                input { aria_label: "音量", r#type: "range", min: "0", max: "1", step: "0.01", value: "{snap.volume}",
                    oninput: move |e| if let Ok(v) = e.value().parse() { s.send(Command::Volume(v)); }
                }
                span { "{(snap.volume * 100.0).round():.0}%" }
            }
        }
    }
}
#[component]
fn Settings() -> Element {
    let mut s = use_context::<State>();
    rsx! {
        section { class: "settings-page", h2 { "让它更像你。" }
            online_ui::AccountSettings {}
            if cfg!(windows) {
                div { class:"setting-row", div {h3 {"关闭窗口时"} p {"缩到托盘后继续播放。单击托盘图标恢复窗口，右键可切歌或退出。"}}
                    select {aria_label:"关闭窗口时",value:s.close_action.read().value(),onchange:move |e|s.close_action.set(match e.value().as_str(){"tray"=>CloseAction::Tray,"exit"=>CloseAction::Exit,_=>CloseAction::Ask}),
                        option {value:"ask","每次询问"} option {value:"tray","缩到托盘"} option {value:"exit","退出播放器"}
                    }
                }
                div {class:"setting-row",div {h3 {"后台播放"} p {"普通最小化保留任务栏预览和切歌按钮。"}}
                    button {class:"toggle",onclick:move |_|s.hide_requested.set(true),"立即缩到托盘"}
                }
            }
            div {class:"setting-row",div {h3 {"歌词显示"} p {"双语显示原文和歌词源提供的译文；缺少译文时显示原文。"}}
                select {aria_label:"歌词显示模式",value:"{s.lyric_mode}",onchange:move |e|if let Ok(mode)=e.value().parse::<usize>(){s.lyric_mode.set(mode.min(2));},
                    option {value:"0","原文"} option {value:"1","双语（原文 + 译文）"} option {value:"2","仅译文"}
                }
            }
            div { class: "setting-row", div { h3 { "强调色" } p { "用一点颜色，点亮你的音乐。" } }
                div { class: "swatches", for (i, color) in ["#65dfc1", "#ff986c", "#75adff"].iter().enumerate() {
                    button { class: if (s.accent)() == i { "swatch chosen" } else { "swatch" }, style: "background:{color}",
                        aria_label: ["薄荷绿", "珊瑚橙", "晴空蓝"][i], onclick: move |_| s.accent.set(i) }
                } }
            }
            div { class: "setting-row", div { h3 { "减少动态效果" } p { "关闭透视翻转和进入动画。" } }
                button { class: "toggle", aria_label: "减少动态效果", aria_pressed: "{s.reduced}", onclick: move |_| { let v = !(s.reduced)(); s.reduced.set(v); }, if (s.reduced)() { "已开启" } else { "已关闭" } }
            }
            div { class: "setting-row", div { h3 { "添加本地音乐" } p { "支持 MP3、FLAC、WAV 和 OGG。" } }
                div {class:"import-options",button {class:"primary",disabled:s.snapshot.read().scanning,onclick:move |_|import_folder(s),"扫描文件夹"}
                    button { class: "toggle", onclick: move |_| import_music(s), "选择文件（可多选）" }
                }
            }
            p { class: "muted", "Reimu Player / WP UI · 0.1.0" }
        }
    }
}
#[component]
fn Cover(art: usize, large: bool) -> Element {
    let size = if large { "art-large" } else { "art-small" };
    let _ = art;
    rsx! {
        div { class: "cover missing-cover {size}", aria_hidden: "true", Icon {name:"music"} }
    }
}
#[component]
fn Icon(name: String) -> Element {
    let path = match name.as_str() {
        "search" => "M21 21l-5-5M18 10a8 8 0 1 1-16 0 8 8 0 0 1 16 0",
        "library" => "M4 3v18M9 3v18M14 3v18M18 4l3 16",
        "heart" | "heart-filled" => "M20.8 4.6a5.5 5.5 0 0 0-7.8 0L12 5.7l-1.1-1.1a5.5 5.5 0 0 0-7.8 7.8L12 21l8.8-8.6a5.5 5.5 0 0 0 0-7.8Z",
        "queue" => "M3 5h18M3 11h18M3 17h10m4-3 5 3-5 3Z",
        "add" => "M12 4v16M4 12h16",
        "settings" => "M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1Z M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0",
        "play" => "M8 4l12 8-12 8Z", "pause" => "M8 5v14M16 5v14",
        "previous" => "M5 5v14M19 5 7 12l12 7Z", "next" => "M19 5v14M5 5l12 7-12 7Z",
        "repeat" => "m17 2 4 4-4 4M3 11V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4m14-1v2a3 3 0 0 1-3 3H3",
        "shuffle" => "m18 14 4 4-4 4m0-20 4 4-4 4M2 18h2.5a6 6 0 0 0 5-2.7l5-6.6A6 6 0 0 1 19.5 6H22M2 6h2.5a6 6 0 0 1 5 2.7l5 6.6a6 6 0 0 0 5 2.7H22",
        "order" => "M4 6h14m-4-4 4 4-4 4M4 12h8M4 18h14m-4-4 4 4-4 4",
        "volume" => "M3 9h4l5-5v16l-5-5H3ZM16 8a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14",
        "down" => "m5 9 7 7 7-7", "close" => "m6 6 12 12M6 18 18 6",
        "equalizer" => "M5 9v6m5-11v16m5-13v10m5-6v2",
        _ => "M9 18V5l11-2v13M9 18c0 2-6 3-6 0s6-3 6 0m11-2c0 2-6 3-6 0s6-3 6 0",
    };
    rsx! { svg { class: "icon", view_box: "0 0 24 24", fill: if name == "heart-filled" { "currentColor" } else { "none" },
        stroke: "currentColor", stroke_width: "1.5", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true", path { d: path }
    } }
}
