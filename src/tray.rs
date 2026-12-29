//! A user-visible Windows notification icon. Its thread never reads the
//! clipboard or owns capture state; it dispatches only explicit UI actions.
use std::{
    io,
    sync::{atomic::AtomicBool, Arc},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Toggle,
    Quit,
}

#[cfg(windows)]
mod windows {
    use super::*;
    use eframe::egui::Context;
    use std::{
        cell::Cell,
        ffi::c_void,
        mem, ptr,
        sync::{atomic::Ordering, mpsc},
        thread,
    };
    type Hwnd = isize;
    type Handle = isize;
    const WM_DESTROY: u32 = 0x0002;
    const WM_CLOSE: u32 = 0x0010;
    const WM_CANCELMODE: u32 = 0x001f;
    const WM_NCCREATE: u32 = 0x0081;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_TIMER: u32 = 0x0113;
    const WM_CONTEXTMENU: u32 = 0x007b;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_LBUTTONDBLCLK: u32 = 0x0203;
    const WM_RBUTTONUP: u32 = 0x0205;
    const WM_APP: u32 = 0x8000;
    const TRAY_EVENT: u32 = WM_APP + 25;
    const SHOW_WINDOW: u32 = WM_APP + 26;
    // Only executable --tray-demo synthetic fixtures accept this message.
    const FIXTURE_QUIT: u32 = WM_APP + 27;
    const NIN_SELECT: u32 = 0x0400;
    const NIN_KEYSELECT: u32 = 0x0401;
    const GWLP_USERDATA: i32 = -21;
    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIM_SETVERSION: u32 = 4;
    const NIF_MESSAGE: u32 = 1;
    const NIF_ICON: u32 = 2;
    const NIF_TIP: u32 = 4;
    const NIF_SHOWTIP: u32 = 0x80;
    const ID: u32 = 1;
    const CLASS: &str = "NexusCapture.Tray.5d72c7ec-168b-48ad-a2b7-1bf975850d8b";
    const TITLE: &str = "Nexus private capture controls";
    const TIMER: usize = 1;
    const SHOW: usize = 101;
    const TOGGLE: usize = 102;
    const QUIT: usize = 103;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        point: Point,
        private: u32,
    }
    #[repr(C)]
    struct WndClass {
        style: u32,
        proc: Option<WndProc>,
        cls_extra: i32,
        wnd_extra: i32,
        instance: Handle,
        icon: Handle,
        cursor: Handle,
        background: Handle,
        menu: *const u16,
        name: *const u16,
    }
    #[repr(C)]
    struct CreateStruct {
        params: *mut c_void,
        instance: Handle,
        menu: Handle,
        parent: Hwnd,
        cy: i32,
        cx: i32,
        y: i32,
        x: i32,
        style: i32,
        name: *const u16,
        class: *const u16,
        ex_style: u32,
    }
    #[repr(C)]
    struct NotifyData {
        size: u32,
        hwnd: Hwnd,
        id: u32,
        flags: u32,
        callback: u32,
        icon: Handle,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        version_or_timeout: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid: [u8; 16],
        balloon_icon: Handle,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Handle;
    }
    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const WndClass) -> u16;
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        fn DestroyWindow(hwnd: Hwnd) -> i32;
        fn IsWindow(hwnd: Hwnd) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn InvalidateRect(hwnd: Hwnd, rect: *const c_void, erase: i32) -> i32;
        fn RedrawWindow(hwnd: Hwnd, rect: *const c_void, region: Handle, flags: u32) -> i32;
        fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
        fn PostQuitMessage(code: i32);
        fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn RegisterWindowMessageW(name: *const u16) -> u32;
        fn LoadIconW(instance: Handle, name: *const u16) -> Handle;
        fn SetTimer(hwnd: Hwnd, id: usize, interval: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
        fn ShowWindowAsync(hwnd: Hwnd, cmd: i32) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn CreatePopupMenu() -> Handle;
        fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
        fn DestroyMenu(menu: Handle) -> i32;
        fn TrackPopupMenu(
            menu: Handle,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            hwnd: Hwnd,
            rect: *const c_void,
        ) -> u32;
        fn GetCursorPos(pos: *mut Point) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *mut NotifyData) -> i32;
    }

    // A recreated eframe window can invalidate the original HWND. Never
    // act on a recycled handle belonging to another process.
    fn own_window(hwnd: Hwnd) -> bool {
        let mut pid = 0;
        unsafe {
            IsWindow(hwnd) != 0
                && GetWindowThreadProcessId(hwnd as *mut c_void, &mut pid) != 0
                && pid == std::process::id()
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    struct State {
        main_hwnd: Hwnd,
        ctx: Context,
        active: Arc<AtomicBool>,
        handler: Box<dyn Fn(TrayAction) -> bool + Send + 'static>,
        icon: Handle,
        taskbar_created: u32,
        fixture_mode: bool,
        added: Cell<bool>,
        last_active: Cell<bool>,
    }
    impl State {
        fn data(&self, hwnd: Hwnd) -> NotifyData {
            // All-zero is valid for the Win32 struct (no Rust references).
            let mut data: NotifyData = unsafe { mem::zeroed() };
            data.size = mem::size_of::<NotifyData>() as u32;
            data.hwnd = hwnd;
            data.id = ID;
            data.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
            data.callback = TRAY_EVENT;
            data.icon = self.icon;
            let tip = if self.active.load(Ordering::Acquire) {
                "Nexus — Monitoring"
            } else {
                "Nexus — Paused"
            };
            for (d, s) in data.tip.iter_mut().zip(tip.encode_utf16()) {
                *d = s;
            }
            data
        }
        fn add(&self, hwnd: Hwnd) -> bool {
            let mut data = self.data(hwnd);
            // Request a modern protocol but retain compatibility with legacy events.
            let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &mut data) } != 0;
            self.added.set(ok);
            if ok {
                data.version_or_timeout = 4;
                unsafe {
                    Shell_NotifyIconW(NIM_SETVERSION, &mut data);
                }
                self.last_active.set(self.active.load(Ordering::Acquire));
            }
            ok
        }
        fn remove(&self, hwnd: Hwnd) {
            if self.added.replace(false) {
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &mut self.data(hwnd));
                }
            }
        }
        fn refresh(&self, hwnd: Hwnd) {
            let now = self.active.load(Ordering::Acquire);
            if !self.added.get() {
                self.add(hwnd);
            } else if now != self.last_active.get() {
                if unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut self.data(hwnd)) } != 0 {
                    self.last_active.set(now);
                } else {
                    // A restarted shell can lose the icon even before our
                    // window observes TaskbarCreated.
                    self.added.set(false);
                    self.add(hwnd);
                }
            }
        }
        // Synthetic-fixture-only diagnostics. The normal app never writes
        // capture or process telemetry to this file.
        fn fixture_trace(&self, line: std::fmt::Arguments<'_>) {
            use std::{io::Write, os::windows::fs::MetadataExt};
            if !self.fixture_mode {
                return;
            }
            let Some(path) = std::env::var_os("NEXUS_TRAY_SMOKE_LOG").map(std::path::PathBuf::from)
            else {
                return;
            };
            let temp = std::fs::canonicalize(std::env::temp_dir()).ok();
            let parent = path.parent().and_then(|p| std::fs::canonicalize(p).ok());
            if !path.is_absolute()
                || !parent.zip(temp).is_some_and(|(p, t)| p.starts_with(t))
                || !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
            {
                return;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                return;
            };
            if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
                return;
            }
            if let Ok(mut log) = std::fs::OpenOptions::new().append(true).open(&path) {
                let _ = writeln!(log, "{line}");
            }
        }
        fn dispatch(&self, hwnd: Hwnd, action: TrayAction) {
            self.fixture_trace(format_args!("tray received {action:?}"));
            // Never unwind through a Win32 callback.
            let show =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.handler)(action)))
                    .unwrap_or(false);
            let valid = own_window(self.main_hwnd);
            if show && valid {
                // SW_SHOW is explicit for a hidden (not minimized) winit
                // viewport. SW_RESTORE is reserved for iconic windows, so
                // merely revealing a normal/maximized window does not resize.
                let visible_before = unsafe { IsWindowVisible(self.main_hwnd) };
                let iconic = unsafe { IsIconic(self.main_hwnd) } != 0;
                let rc = unsafe { ShowWindowAsync(self.main_hwnd, if iconic { 9 } else { 5 }) };
                let focus = unsafe { SetForegroundWindow(self.main_hwnd) };
                let invalidate = unsafe { InvalidateRect(self.main_hwnd, ptr::null(), 0) };
                // Schedule paint, never synchronously call the main
                // thread while it might be waiting for this tray thread.
                let redraw = unsafe {
                    RedrawWindow(self.main_hwnd, ptr::null(), 0, 0x0001 | 0x0080 | 0x0400)
                };
                self.fixture_trace(format_args!("tray {action:?}: valid={valid} visible_before={visible_before} iconic={iconic} show={rc} focus={focus} invalidate={invalidate} redraw={redraw} visible_now={}",unsafe{IsWindowVisible(self.main_hwnd)}));
            } else {
                self.fixture_trace(format_args!("tray {action:?}: show={show} valid={valid}"));
            }
            self.ctx.request_repaint();
            if unsafe { IsWindow(hwnd) } != 0 {
                self.refresh(hwnd);
            }
        }
        fn menu(&self, hwnd: Hwnd) {
            struct Menu(Handle);
            impl Drop for Menu {
                fn drop(&mut self) {
                    unsafe {
                        DestroyMenu(self.0);
                    }
                }
            }
            let menu = Menu(unsafe { CreatePopupMenu() });
            if menu.0 == 0 {
                return;
            }
            let toggle = if self.active.load(Ordering::Acquire) {
                "Pause monitoring"
            } else {
                "Resume monitoring"
            };
            let ok = unsafe {
                AppendMenuW(menu.0, 0, SHOW, wide("Show Nexus").as_ptr()) != 0
                    && AppendMenuW(menu.0, 0, TOGGLE, wide(toggle).as_ptr()) != 0
                    && AppendMenuW(menu.0, 0x0800, 0, ptr::null()) != 0
                    && AppendMenuW(menu.0, 0, QUIT, wide("Quit Nexus").as_ptr()) != 0
            };
            if !ok {
                return;
            }
            let mut p = Point { x: 0, y: 0 };
            if unsafe { GetCursorPos(&mut p) } == 0 {
                return;
            }
            unsafe {
                SetForegroundWindow(hwnd);
            }
            // Return command ID instead of sending WM_COMMAND during nested
            // menu dispatch. TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON.
            let choice = unsafe {
                TrackPopupMenu(
                    menu.0,
                    0x0100 | 0x0080 | 0x0002,
                    p.x,
                    p.y,
                    0,
                    hwnd,
                    ptr::null(),
                )
            };
            if unsafe { IsWindow(hwnd) } == 0 {
                return;
            }
            unsafe {
                PostMessageW(hwnd, 0, 0, 0);
            } // dismiss correctly on outside click
            let action = match choice as usize {
                SHOW => TrayAction::Show,
                TOGGLE => TrayAction::Toggle,
                QUIT => TrayAction::Quit,
                _ => return,
            };
            self.dispatch(hwnd, action);
        }
    }

    unsafe extern "system" fn proc(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
        if msg == WM_NCCREATE {
            let create = &*(lparam as *const CreateStruct);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.params as isize);
            // Default initialization establishes the window title for FindWindowW.
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if data.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        // Only shared references are used because TrackPopupMenu can run a
        // nested event loop and re-enter this procedure.
        let state = &*data;
        if msg == state.taskbar_created && msg != 0 {
            state.added.set(false);
            state.add(hwnd);
            return 0;
        }
        match msg {
            TRAY_EVENT => {
                match (lparam as u32) & 0xffff {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK | NIN_SELECT | NIN_KEYSELECT => {
                        state.dispatch(hwnd, TrayAction::Show)
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => state.menu(hwnd),
                    _ => {}
                }
                0
            }
            SHOW_WINDOW => {
                state.dispatch(hwnd, TrayAction::Show);
                0
            }
            FIXTURE_QUIT if state.fixture_mode => {
                state.dispatch(hwnd, TrayAction::Quit);
                0
            }
            WM_TIMER if wparam == TIMER => {
                state.refresh(hwnd);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER);
                state.remove(hwnd);
                PostQuitMessage(0);
                0
            }
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn thread_main(
        main_hwnd: Hwnd,
        ctx: Context,
        active: Arc<AtomicBool>,
        handler: Box<dyn Fn(TrayAction) -> bool + Send + 'static>,
        ready: mpsc::SyncSender<io::Result<Hwnd>>,
    ) {
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let class = wide(CLASS);
        let title = wide(TITLE);
        let mut icon = unsafe { LoadIconW(instance, 1 as *const u16) };
        if icon == 0 {
            icon = unsafe { LoadIconW(0, 32512 as *const u16) };
        } // shared system fallback
        let cls = WndClass {
            style: 0,
            proc: Some(proc),
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon,
            cursor: 0,
            background: 0,
            menu: ptr::null(),
            name: class.as_ptr(),
        };
        if unsafe { RegisterClassW(&cls) } == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(1410) {
                let _ = ready.send(Err(err));
                return;
            }
        }
        let taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let args = std::env::args_os().skip(1).collect::<Vec<_>>();
        let fixture_mode = args.len() == 1 && args[0] == "--tray-demo";
        let state = Box::new(State {
            main_hwnd,
            ctx,
            active,
            handler,
            icon,
            taskbar_created,
            fixture_mode,
            added: Cell::new(false),
            last_active: Cell::new(false),
        });
        // Hidden, zero-sized top-level window (not HWND_MESSAGE: the latter
        // cannot receive the Explorer "TaskbarCreated" broadcast).
        let hwnd = unsafe {
            CreateWindowExW(
                0x80,
                class.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance as *mut c_void,
                (&*state as *const State).cast_mut().cast(),
            ) as Hwnd
        };
        if hwnd == 0 {
            let _ = ready.send(Err(io::Error::last_os_error()));
            return;
        }
        if !state.add(hwnd) {
            unsafe {
                DestroyWindow(hwnd);
            }
            let _ = ready.send(Err(io::Error::other(
                "Windows notification area is unavailable.",
            )));
            return;
        }
        if unsafe { SetTimer(hwnd, TIMER, 750, ptr::null()) } == 0 {
            unsafe {
                DestroyWindow(hwnd);
            }
            let _ = ready.send(Err(io::Error::other(
                "Cannot start notification area status timer.",
            )));
            return;
        }
        if ready.send(Ok(hwnd)).is_err() {
            unsafe {
                DestroyWindow(hwnd);
            }
            return;
        }
        let mut msg: Msg = unsafe { mem::zeroed() };
        loop {
            let n = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
            if n <= 0 {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        // Also clean up if GetMessageW itself failed rather than WM_QUIT.
        if unsafe { IsWindow(hwnd) } != 0 {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
        drop(state);
    }

    pub struct Tray {
        hwnd: Hwnd,
        thread: Option<thread::JoinHandle<()>>,
    }
    impl Tray {
        pub fn new(
            main_hwnd: Hwnd,
            ctx: Context,
            active: Arc<AtomicBool>,
            handler: Box<dyn Fn(TrayAction) -> bool + Send + 'static>,
        ) -> io::Result<Self> {
            if !own_window(main_hwnd) {
                return Err(io::Error::other(
                    "Nexus window unavailable for tray controls.",
                ));
            }
            let (tx, rx) = mpsc::sync_channel(1);
            let worker = thread::Builder::new()
                .name("Nexus tray".into())
                .spawn(move || thread_main(main_hwnd, ctx, active, handler, tx))?;
            match rx.recv() {
                Ok(Ok(hwnd)) => Ok(Self {
                    hwnd,
                    thread: Some(worker),
                }),
                Ok(Err(e)) => {
                    let _ = worker.join();
                    Err(e)
                }
                Err(_) => {
                    let _ = worker.join();
                    Err(io::Error::other("Notification area worker stopped."))
                }
            }
        }
    }
    impl Drop for Tray {
        fn drop(&mut self) {
            if own_window(self.hwnd) {
                unsafe {
                    PostMessageW(self.hwnd, WM_CANCELMODE, 0, 0);
                    PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                }
            }
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
    pub fn show_existing() -> bool {
        let hwnd = unsafe { FindWindowW(wide(CLASS).as_ptr(), wide(TITLE).as_ptr()) };
        if hwnd == 0 {
            return false;
        }
        let mut pid = 0;
        // Grant only the existing app the activation permission inherited
        // from a foreground shortcut launch; never grant ASFW_ANY.
        unsafe {
            GetWindowThreadProcessId(hwnd as *mut c_void, &mut pid);
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            PostMessageW(hwnd, SHOW_WINDOW, 0, 0) != 0
        }
    }
}

#[cfg(windows)]
pub use windows::{show_existing, Tray};
#[cfg(not(windows))]
pub struct Tray;
#[cfg(not(windows))]
impl Tray {
    pub fn new(
        _: isize,
        _: eframe::egui::Context,
        _: Arc<AtomicBool>,
        _: Box<dyn Fn(TrayAction) -> bool + Send + 'static>,
    ) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Windows notification area only",
        ))
    }
}
#[cfg(not(windows))]
pub fn show_existing() -> bool {
    false
}
