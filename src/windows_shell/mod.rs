pub mod instance;
mod media;
mod native;
use crate::{preferences, CloseAction, Command, State};
use dioxus::{
    desktop::{tao::platform::windows::WindowExtWindows, use_window},
    prelude::*,
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;

#[derive(Clone, Copy, Debug)]
enum Action {
    Close,
    Menu,
    Restore,
    Exit,
    Previous,
    Next,
    Toggle,
    Play,
    Pause,
    Seek(f64),
    Taskbar,
    Explorer,
}

fn trace(note: &str) {
    if std::env::args().any(|a| a == "--inspect") {
        use std::io::Write;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(crate::app_paths::data_dir().join("windows-shell.log"))
        {
            let _ = writeln!(log, "{note}");
        }
    }
}

pub fn use_shell(mut s: State, settings: Memo<preferences::Preferences>) -> Element {
    let window = use_window();
    let mut maximized = use_signal(|| window.is_maximized());
    let mut prompt = use_signal(|| false);
    let mut remember = use_signal(|| false);
    let mut choice = use_signal(|| None::<CloseAction>);
    let chrome = window.clone();
    use_future(move || {
        let window = window.clone();
        async move {
            let hwnd = HWND(window.hwnd() as *mut _);
            let (tx, rx) = mpsc::channel();
            let mut shell = match native::Shell::new(hwnd, tx.clone()) {
                Ok(shell) => shell,
                Err(e) => {
                    s.storage_error
                        .set(Some(format!("无法启用托盘和任务栏控制：{e}")));
                    return;
                }
            };
            let mut media = match media::Media::new(hwnd, tx.clone()) {
                Ok(media) => {
                    trace("SMTC ready");
                    Some(media)
                }
                Err(e) => {
                    trace(&format!("SMTC init: {e}"));
                    s.storage_error
                        .set(Some("系统媒体控制不可用，仍可使用托盘控制播放。".into()));
                    None
                }
            };
            let mut bar_due = Instant::now();
            let mut bar_state = None;
            let mut media_error = false;
            loop {
                let zoom = window.is_maximized();
                if zoom != *maximized.peek() {
                    maximized.set(zoom);
                }
                if instance::requested() {
                    let _ = tx.send(Action::Restore);
                }
                let snap = s.backend.read().snapshot();
                let mut close = if *s.hide_requested.peek() {
                    s.hide_requested.set(false);
                    Some(CloseAction::Tray)
                } else {
                    None
                };
                if let Some(selected) = choice.take() {
                    if *remember.peek() {
                        let mut prefs = *settings.peek();
                        prefs.close_action = selected;
                        if let Err(e) = preferences::save(&prefs) {
                            prompt.set(false);
                            s.storage_error.set(Some(format!("关闭选项未保存：{e}")));
                            continue;
                        }
                        s.close_action.set(selected);
                    }
                    close = Some(selected);
                }
                while let Ok(mut action) = rx.try_recv() {
                    if matches!(action, Action::Menu) {
                        let Some(item) = shell.menu(snap.playing) else {
                            continue;
                        };
                        action = item;
                    }
                    trace(&format!("event {action:?}"));
                    match action {
                        Action::Close => close = Some(*s.close_action.peek()),
                        Action::Exit => close = Some(CloseAction::Exit),
                        Action::Restore => {
                            shell.restore();
                            bar_state = None;
                            bar_due = Instant::now();
                        }
                        Action::Toggle => s.send(Command::Toggle),
                        Action::Previous => s.send(Command::SkipPrevious),
                        Action::Next => s.send(Command::Next),
                        Action::Play => s.send(Command::SetPlaying(true)),
                        Action::Pause => s.send(Command::SetPlaying(false)),
                        Action::Seek(t) => s.send(Command::Seek(t)),
                        Action::Explorer => shell.explorer_restarted(),
                        Action::Taskbar => {
                            let result = shell.taskbar(snap.playing, true);
                            trace(&format!("taskbar created {result:?}"));
                            bar_state = result.ok().map(|_| snap.playing);
                        }
                        Action::Menu => {}
                    }
                }
                match close {
                    Some(CloseAction::Ask) => {
                        shell.restore();
                        if !*prompt.peek() {
                            remember.set(false);
                            prompt.set(true);
                        }
                    }
                    Some(CloseAction::Tray) => {
                        prompt.set(false);
                        if !shell.hide() {
                            s.storage_error
                                .set(Some("托盘图标创建失败，窗口已保留。".into()));
                        } else {
                            trace("tray hidden");
                        }
                    }
                    Some(CloseAction::Exit) => {
                        drop(media);
                        drop(shell);
                        window.close();
                        return;
                    }
                    None => {}
                }
                if bar_state != Some(snap.playing) && Instant::now() >= bar_due {
                    let result = shell.taskbar(snap.playing, false);
                    trace(&format!("taskbar {result:?}"));
                    if result.is_ok() {
                        bar_state = Some(snap.playing);
                    } else {
                        bar_due = Instant::now() + Duration::from_secs(2);
                    }
                }
                if let Some(m) = &mut media {
                    if let Err(e) = m.sync(&snap) {
                        if !media_error {
                            trace(&format!("SMTC update: {e}"));
                            media_error = true;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    });
    use_effect(move || {
        if prompt() {
            document::eval("document.querySelector('.close-dialog')?.showModal()");
        }
    });
    rsx! {
        div {class:"window-chrome",
            div {class:"window-drag",aria_hidden:"true"}
            button {aria_label:"最小化",title:"最小化",onclick:{let window=chrome.clone();move |_|window.set_minimized(true)},
                span {class:"caption-min"}
            }
            button {aria_label:if maximized(){"还原"}else{"最大化"},title:if maximized(){"还原"}else{"最大化"},
                onclick:{let window=chrome.clone();move |_|window.toggle_maximized()},
                span {class:if maximized(){"caption-restore"}else{"caption-max"}}
            }
            button {class:"caption-close",aria_label:"关闭窗口",title:"关闭窗口",
                onclick:move |_|native::request_close(HWND(chrome.hwnd() as *mut _)),
                span {}
            }
        }
        if prompt() {
            dialog {class:"close-dialog",aria_label:"关闭播放器",oncancel:move |_|prompt.set(false),
                h2 {"关闭播放器？"}
                p {"缩到托盘后，音乐会继续播放。单击托盘图标即可返回。"}
                label {input {r#type:"checkbox",checked:remember(),onchange:move|e|remember.set(e.checked())} "记住我的选择"}
                div {class:"close-actions",
                    button {class:"primary", onclick:move |_|choice.set(Some(CloseAction::Tray)),"缩到托盘"}
                    button {class:"toggle", onclick:move |_|choice.set(Some(CloseAction::Exit)),"退出播放器"}
                    button {class:"toggle", onclick:move |_|prompt.set(false),"取消"}
                }
            }
        }
    }
}
