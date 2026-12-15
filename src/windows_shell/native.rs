use super::Action;
use std::{cell::RefCell, sync::mpsc::Sender};
use windows::{
    core::{w, Result, HSTRING},
    Win32::{
        Foundation::*,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub(super) fn request_close(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

const TRAY: u32 = WM_APP + 0x34a;
const SUBCLASS: usize = 0x524d;
const PREV: u32 = 101;
const TOGGLE: u32 = 102;
const NEXT: u32 = 103;
const OPEN: u32 = 104;
const QUIT: u32 = 105;

struct Routing {
    tx: Sender<Action>,
    created: u32,
    explorer: u32,
}
thread_local! { static ROUTE:RefCell<Option<Routing>>=const{RefCell::new(None)}; }

fn decode(id: u32) -> Option<Action> {
    match id {
        PREV => Some(Action::Previous),
        TOGGLE => Some(Action::Toggle),
        NEXT => Some(Action::Next),
        OPEN => Some(Action::Restore),
        QUIT => Some(Action::Exit),
        _ => None,
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // Do not hold a RefCell borrow while calling the shell: popup menus pump messages.
    let action = ROUTE.with_borrow(|r| {
        let r = r.as_ref()?;
        match msg {
            WM_CLOSE => Some(Action::Close),
            WM_COMMAND if (wp.0 >> 16) as u32 == THBN_CLICKED => decode(wp.0 as u32 & 0xffff),
            TRAY if lp.0 as u32 == WM_LBUTTONUP => Some(Action::Restore),
            TRAY if lp.0 as u32 == WM_RBUTTONUP => Some(Action::Menu),
            m if m != 0 && m == r.created => Some(Action::Taskbar),
            m if m != 0 && m == r.explorer => Some(Action::Explorer),
            _ => None,
        }
        .map(|a| (r.tx.clone(), a))
    });
    if let Some((tx, a)) = action {
        if tx.send(a).is_ok() && matches!(msg, WM_CLOSE | TRAY | WM_COMMAND) {
            return LRESULT(0);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}
impl Icon {
    fn new(id: u32) -> Result<Self> {
        let mut pixels = [0u32; 32 * 32];
        let mut mask = [0xffu8; 128];
        for y in 0i32..32 {
            for x in 0i32..32 {
                let px = if id == PREV { 31 - x } else { x };
                let triangle = |start: i32, end: i32| {
                    px >= start && px <= end && (2 * y - 31).abs() <= ((end - px) * 3 / 2 + 1)
                };
                let ink = match id {
                    PREV | NEXT => {
                        triangle(5, 21) || ((22..26).contains(&px) && (4..28).contains(&y))
                    }
                    TOGGLE => triangle(7, 26),
                    0 => ((6..13).contains(&x) || (19..26).contains(&x)) && (5..27).contains(&y),
                    _ => {
                        (x - 10).pow(2) + (y - 22).pow(2) <= 35
                            || ((12..16).contains(&x) && (5..23).contains(&y))
                            || ((12..26).contains(&x) && (5..10).contains(&y))
                    }
                };
                let i = (y * 32 + x) as usize;
                if ink || (id == OPEN && (2 * x - 31).pow(2) + (2 * y - 31).pow(2) < 1000) {
                    pixels[i] = if id != OPEN {
                        0xff56d9b2
                    } else if ink {
                        0xff10241e
                    } else {
                        0xff65dfc1
                    };
                    mask[i / 8] &= !(128 >> (i % 8));
                }
            }
        }
        unsafe { CreateIcon(None, 32, 32, 1, 32, mask.as_ptr(), pixels.as_ptr().cast()).map(Self) }
    }
}

fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    for (dst, src) in out.iter_mut().take(N - 1).zip(text.encode_utf16()) {
        *dst = src;
    }
    out
}
pub(super) struct Shell {
    pub hwnd: HWND,
    icons: [Icon; 5],
    bar: Option<ITaskbarList3>,
    added: bool,
    playing: bool,
    hidden: bool,
}
impl Shell {
    pub fn new(hwnd: HWND, tx: Sender<Action>) -> Result<Self> {
        let icons = [
            Icon::new(PREV)?,
            Icon::new(TOGGLE)?,
            Icon::new(NEXT)?,
            Icon::new(0)?,
            Icon::new(OPEN)?,
        ];
        unsafe {
            let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
            let explorer = RegisterWindowMessageW(w!("TaskbarCreated"));
            SetWindowSubclass(hwnd, Some(procedure), SUBCLASS, 0).ok()?;
            super::instance::register(hwnd);
            ROUTE.with_borrow_mut(|r| {
                *r = Some(Routing {
                    tx,
                    created,
                    explorer,
                })
            });
        }
        Ok(Self {
            hwnd,
            icons,
            bar: None,
            added: false,
            playing: false,
            hidden: false,
        })
    }
    pub fn taskbar(&mut self, playing: bool, recreate: bool) -> Result<()> {
        if recreate {
            self.added = false;
            self.bar = None;
        }
        if self.hidden || (self.added && self.playing == playing) {
            return Ok(());
        }
        let button = |id, icon: &Icon, label| THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP,
            iId: id,
            hIcon: icon.0,
            szTip: wide(label),
            ..Default::default()
        };
        let buttons = [
            button(PREV, &self.icons[0], "上一首"),
            button(
                TOGGLE,
                &self.icons[if playing { 3 } else { 1 }],
                if playing { "暂停" } else { "播放" },
            ),
            button(NEXT, &self.icons[2], "下一首"),
        ];
        unsafe {
            if self.bar.is_none() {
                let bar: ITaskbarList3 =
                    CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
                bar.HrInit()?;
                self.bar = Some(bar);
            }
            if let Some(bar) = &self.bar {
                if self.added {
                    bar.ThumbBarUpdateButtons(self.hwnd, &buttons)?;
                } else {
                    bar.ThumbBarAddButtons(self.hwnd, &buttons)?;
                    self.added = true;
                }
            }
        }
        self.playing = playing;
        Ok(())
    }
    fn notify(&self, op: NOTIFY_ICON_MESSAGE) -> bool {
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icons[4].0,
            szTip: wide("Reimu 音乐 · 单击打开，右键控制播放"),
            ..Default::default()
        };
        unsafe { Shell_NotifyIconW(op, &data).as_bool() }
    }
    pub fn hide(&mut self) -> bool {
        if !self.hidden && !self.notify(NIM_ADD) {
            return false;
        }
        self.hidden = true;
        self.added = false;
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        true
    }
    pub fn restore(&mut self) {
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if IsIconic(self.hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            let _ = BringWindowToTop(self.hwnd);
            if !SetForegroundWindow(self.hwnd).as_bool() && GetForegroundWindow() != self.hwnd {
                // Windows may deny focus to background launches. Signal the
                // existing taskbar button without making the window topmost.
                let _ = FlashWindowEx(&FLASHWINFO {
                    cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                    hwnd: self.hwnd,
                    dwFlags: FLASHW_TRAY,
                    uCount: 3,
                    dwTimeout: 0,
                });
            }
        }
        if self.hidden {
            self.notify(NIM_DELETE);
            self.hidden = false;
        }
    }
    pub fn explorer_restarted(&mut self) {
        self.added = false;
        self.bar = None;
        if self.hidden && !self.notify(NIM_ADD) {
            self.restore();
        }
    }
    pub fn menu(&self, playing: bool) -> Option<Action> {
        unsafe {
            let mut point = POINT::default();
            GetCursorPos(&mut point).ok()?;
            let menu = CreatePopupMenu().ok()?;
            for (id, text) in [
                (OPEN, "打开 Reimu"),
                (PREV, "上一首"),
                (TOGGLE, if playing { "暂停" } else { "播放" }),
                (NEXT, "下一首"),
                (QUIT, "退出播放器"),
            ] {
                let _ = AppendMenuW(menu, MF_STRING, id as usize, &HSTRING::from(text));
            }
            let _ = SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                point.x,
                point.y,
                None,
                self.hwnd,
                None,
            )
            .0;
            let _ = DestroyMenu(menu);
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            decode(id as u32)
        }
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        if self.hidden {
            self.notify(NIM_DELETE);
        }
        unsafe {
            super::instance::unregister(self.hwnd);
            let _ = RemoveWindowSubclass(self.hwnd, Some(procedure), SUBCLASS);
        }
        ROUTE.with_borrow_mut(|r| *r = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thumb_and_tray_commands_are_distinct() {
        assert!(matches!(decode(PREV), Some(Action::Previous)));
        assert!(matches!(decode(TOGGLE), Some(Action::Toggle)));
        assert!(matches!(decode(NEXT), Some(Action::Next)));
        assert!(matches!(decode(OPEN), Some(Action::Restore)));
        assert!(matches!(decode(QUIT), Some(Action::Exit)));
        assert!(decode(0).is_none());
    }
}
