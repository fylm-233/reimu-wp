use crate::{online::Request, Icon, State};
use dioxus::prelude::*;
#[component]
pub fn Cloud() -> Element {
    let s = use_context::<State>();
    let v = (s.cloud)();
    let mut query = use_signal(String::new);
    let mut playlist = use_signal(String::new);
    let request = move |r| {
        let mut s = s;
        s.query.set(String::new());
        s.online.read().request(r);
    };
    rsx! {
    section {class:"cloud-page",
    nav {class:"cloud-tabs",role:"tablist",aria_label:"网易云功能",
    button {role:"tab",aria_selected:format!("{}",v.resource_key=="featured:false"),onclick:move |_|request(Request::Featured(false)),"推荐歌单"}
    button {role:"tab",aria_selected:format!("{}",v.resource_key=="featured:true"),onclick:move |_|request(Request::Featured(true)),"排行榜"}
    button {role:"tab",aria_selected:format!("{}",v.resource_key=="daily"),onclick:move |_|request(Request::Daily),"每日推荐"}
    }
    details {class:"cloud-search-tools",open:!v.can_back,
    summary {"搜索网易云 / 打开链接"}
    form {class:"cloud-search",onsubmit:move |_|{let q=query();if !q.trim().is_empty(){request(Request::Search(q));}},
    input {placeholder:"搜索网易云歌曲",aria_label:"网易云搜索",value:"{query}",oninput:move |e|query.set(e.value())}
    button {class:"primary",r#type:"submit",Icon{name:"search"} "搜索"}
    }
    form {class:"cloud-search playlist-input",onsubmit:move |_|{s.online.read().open_link(&playlist());},
    input {placeholder:"歌单 ID / 歌曲、专辑、歌单链接",aria_label:"网易云歌单ID",value:"{playlist}",oninput:move |e|playlist.set(e.value())}
    button {r#type:"submit",class:"toggle","打开链接"}
    }
    }
    CloudResults { library: false }
    }
    }
}

#[component]
pub fn CloudResults(library: bool) -> Element {
    let s = use_context::<State>();
    let v = (s.cloud)();
    let query = (s.query)().trim().to_lowercase();
    let all_loaded = v.tracks.len();
    let tracks: Vec<_> = v
        .tracks
        .iter()
        .filter(|t| {
            format!(
                "{} {} {}",
                t.title,
                t.artists.join(" "),
                t.album.as_deref().unwrap_or_default()
            )
            .to_lowercase()
            .contains(&query)
        })
        .cloned()
        .collect();
    let playlists: Vec<_> = v
        .playlists
        .iter()
        .filter(|p| {
            format!(
                "{} {}",
                p.name,
                p.description.as_deref().unwrap_or_default()
            )
            .to_lowercase()
            .contains(&query)
        })
        .cloned()
        .collect();
    let matching_playlists = playlists.len();
    let loaded = tracks.len();
    let total = v.total;
    let mut last_query = use_signal(String::new);
    let mut last_content = use_signal(|| 0u64);
    let mut start_row = use_signal(|| 0usize);
    let mut row_height = use_signal(|| 84usize);
    let start = start_row().min(loaded.saturating_sub(1));
    let end = (start + 40).min(loaded);
    let row_px = row_height();
    use_effect(move || {
        let view = (s.cloud)();
        let query = (s.query)();
        if query != *last_query.peek() {
            last_query.set(query);
            start_row.set(0);
        }
        if view.content_revision != *last_content.peek() {
            last_content.set(view.content_revision);
            start_row.set(0);
            document::eval(
                "document.querySelector('.workspace')?.scrollTo({top:0,behavior:'instant'})",
            );
        }
    });
    use_effect(move || {
        let _ = (
            (s.cloud)().resource_key,
            (s.cloud)().tracks.len(),
            (s.query)(),
        );
        document::eval(include_str!("../assets/playlist-motion.js"));
    });
    let request = move |r| s.online.read().request(r);
    rsx! {section {class:"cloud-content",
        if v.can_back {div {class:"scope-navigation",button {class:"toggle",onclick:move |_|{if let Some(query)=s.online.read().back(){let mut s=s;s.query.set(query);}},"← 返回上一层"}}}
        if library {
          div {class:"cloud-library-tools",
            if !v.logged_in {span {"登录后查看云端音乐"} button {class:"match-button",onclick:move |_|{let mut s=s;s.page.set(crate::Page::Settings);},"去设置登录"}}
            button {class:"toggle cloud-refresh",disabled:v.busy,onclick:move |_|{request(if (s.library_source)()==1 {Request::MyPlaylists}else{Request::Liked});},"刷新"}
          }
        }
              div {class:"cloud-feedback",role:"status",
                  p {class:"cloud-status", if v.busy {"正在获取网易云内容…"} else {"{v.playback}"}}
              }
              if let Some(ref error)=v.error {p {class:"cloud-error",role:"alert","{error}"}}
              if v.resource_key.starts_with("playlist:"){section {class:"playlist-header",if let Some(cover)=v.playlist_cover.clone(){img {class:"playlist-destination",src:crate::media_assets::thumbnail_url(&cover,384),alt:"歌单封面"}} div {p {class:"eyebrow","PLAYLIST"} h2 {"{v.title}"} p {class:"muted","{all_loaded} 首已载入"}} div {class:"playlist-play-actions",
    button {class:"toggle",disabled:all_loaded==0,onclick:move |_|s.online.read().play_all(true),Icon {name:"shuffle"} "随机播放全部"}
    button {class:"primary",disabled:all_loaded==0,onclick:move |_|s.online.read().play_all(false),Icon {name:"play"} "播放全部"}
    }}}
              div {class:"section-line",h2 {if v.resource_key.starts_with("playlist:"){"曲目"}else{"{v.title}"}} span {
                  if !query.is_empty(){if !v.playlists.is_empty(){"{matching_playlists} 个匹配歌单"}else{"{loaded} 首匹配歌曲"}}else if !v.playlists.is_empty(){"{v.playlists.len()} 个歌单"} else if total>loaded as u64 {"{loaded} / {total} 首"} else {"{loaded} 首"}
              }}
              if !v.busy && v.tracks.is_empty() && v.playlists.is_empty() && v.error.is_none() {
                  p {class:"muted","搜索喜欢的歌曲，或打开推荐歌单与排行榜。"}
              }
              if v.busy && v.tracks.is_empty() && v.playlists.is_empty() {
                  div {class:"album-grid cloud-skeletons",aria_hidden:"true",
                      for _ in 0..8 {div {class:"cloud-skeleton",div {class:"cloud-card-cover"} div {class:"skeleton-line"}}}
                  }
              }
              div {class:"cloud-results virtual-tracks",aria_busy:"{v.busy}","data-count":"{loaded}","data-resource":"{v.resource_key}-{query}",
              input {class:"virtual-offset",r#type:"hidden",oninput:move |e|{if let Some((start,height))=e.value().split_once(','){if let (Ok(start),Ok(height))=(start.parse(),height.parse()){start_row.set(start);row_height.set(height);}}}}
              div {class:"virtual-spacer",style:"height:{start*row_px}px"}

              for (row,t) in tracks.into_iter().enumerate().skip(start).take(40) {
              div {class:"cloud-track",key:"{t.id}",style:"height:{row_px}px","data-row":"{row}","data-song":"{t.id}",
              button {class:"cloud-song",onclick:{let t=t.clone();move |_|s.online.read().play(t.clone())},
              if let Some(url)=t.cover_url.clone(){img {src:crate::media_assets::thumbnail_url(&url,96),alt:"",loading:"lazy",decoding:"async",width:"48",height:"48"}}
              else {span {class:"cloud-cover-placeholder",Icon{name:"music"}}}
              span {strong {"{t.title}"} small {{t.artists.join(" / ")}}}
              }
              div {class:"cloud-track-links", if let Some(path)=v.matching_path.clone(){button {class:"match-button",onclick:{let t=t.clone();move |_|s.online.read().apply_match(path.clone(),t.clone())},"应用封面与歌词"}}
           if let Some(list)=v.playlist_id.clone(){button {onclick:{let id=t.id.clone();move |_|request(Request::Intelligence(id.clone(),list.clone()))},"心动推荐"}}
              if let Some(id)=t.album_id.clone(){button {onclick:move |_|request(Request::Album(id.clone())),{t.album.clone().unwrap_or_else(||"查看专辑".into())}}}
              if let Some(id)=t.artist_ids.first().filter(|id|!id.is_empty()).cloned(){button {onclick:move |_|request(Request::Artist(id.clone())),"艺人"}}
              }
              span {class:"track-duration","{t.duration_text()}"}
              button {class:if v.liked.contains(&t.id){"icon-button favorite"}else{"icon-button"},aria_label:"切换网易云喜欢",onclick:{let id=t.id.clone();let like=!v.liked.contains(&id);move |_|request(Request::Like(id.clone(),like))},Icon{name:"heart"}}
              }
              }
              div {class:"virtual-spacer",style:"height:{loaded.saturating_sub(end)*row_px}px"}
              }
              div {class:"album-grid cloud-playlists",
              for (row,p) in playlists.into_iter().enumerate() {
              button {class:"album-card",key:"{p.id}",style:"--entry-order:{row.min(12)}",onclick:move |_|request(Request::Playlist(p.id.clone(),0)),
              div {class:"cloud-card-cover",
                if let Some(url)=p.cover_url {img {src:crate::media_assets::thumbnail_url(&url,384),alt:"",loading:"lazy",decoding:"async",width:"384",height:"384"}}
              }
              h3 {"{p.name}"} if let Some(desc)=p.description {p {"{desc}"}}
              }
              }
              }
              if !query.is_empty() && loaded==0 && matching_playlists==0 {p {class:"muted","当前页面没有匹配的曲目"}}
              if v.playlist_id.is_some() || loaded>50 {
              div {class:"cloud-pagination",
                if v.playlist_id.is_some() {
                  span {if total>loaded as u64 {"已取 {all_loaded} / 共 {total} 首"} else {"{loaded} 首"}}
                  if v.more {button {class:"toggle",disabled:v.more_busy,onclick:move |_|s.online.read().resume_playlist(),if v.more_busy {"正在继续加载…"} else {"继续加载"}}}
                }
              }
              }
        } }
}

#[component]
pub fn AccountSettings() -> Element {
    let s = use_context::<State>();
    let v = (s.cloud)();
    let request = move |r| s.online.read().request(r);
    rsx! {section {class:"account-settings",aria_label:"网易云账号设置",
        div {class:"setting-row",div {h3 {"网易云音乐账号"} p {class:"account-state",role:"status","{v.account}"} if !v.session_note.is_empty(){p {"{v.session_note}"}}}
            div {class:"cloud-actions",
                button {class:"primary",onclick:move |_|request(Request::Login),if v.logged_in {"切换账号"}else if v.qr.is_some(){"刷新二维码"}else{"扫码登录"}}
                if v.logged_in {button {class:"toggle",onclick:move |_|request(Request::Logout),"退出登录"}}
            }
        }
        if let Some(qr)=v.qr {div {class:"settings-login-qr",img {class:"login-qr",src:qr,alt:"网易云登录二维码"} p {class:"muted","请使用网易云音乐 App 扫码，并在手机上确认登录。"}}}
        if let Some(error)=v.error {if !v.logged_in {p {class:"cloud-error",role:"alert","{error}"}}}
        div {class:"setting-row",div {h3 {"在线音质"} p {"以账号和歌曲实际可用权限为准。"}}
            select {aria_label:"在线音质",value:"{v.quality}",onchange:move |e|if let Ok(i)=e.value().parse(){request(Request::Quality(i));},
                option {value:"0","标准"} option {value:"1","较高"} option {value:"2","极高"} option {value:"3","无损"}
            }
        }
    }}
}
