//! Windows: native child windows for the embedded RDP control, and the keyboard hook that keeps
//! Relay's shortcuts working while a remote desktop has focus.
use super::{Command, Window};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
};
use std::path::PathBuf;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::MapWindowPoints},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

pub const PROPORTIONAL_FONTS: &[&str] = &[r"C:\Windows\Fonts\segoeui.ttf"];
pub const MONOSPACE_FONTS: &[&str] = &[
    r"C:\Windows\Fonts\CascadiaMono.ttf",
    r"C:\Windows\Fonts\consola.ttf",
];
/// The symbol font Windows Terminal also falls back to, for dingbats and technical signs.
pub const SYMBOL_FONTS: &[&str] = &[r"C:\Windows\Fonts\seguisym.ttf"];
pub const EXTRA_PROGRAM_DIRS: &[&str] = &[];

/// Keeps a console program such as ssh.exe from opening a console window of its own.
pub fn background(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Opens `path` with the editor Windows has for its type, which for scripts is not the
/// program that runs them, or in Notepad when there is none.
pub fn edit_with_default(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide("edit".as_ref());
    let file = wide(path.as_os_str());
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean it started.
    if result as usize > 32 {
        return Ok(());
    }
    let mut command = std::process::Command::new("notepad.exe");
    command.arg(path);
    super::spawn_detached(command).map_err(|e| format!("Cannot start Notepad: {e}"))
}

/// The Windows OpenSSH Client feature, or another `ssh.exe` on `PATH`.
pub fn ssh_program() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let system = PathBuf::from(root).join(r"System32\OpenSSH\ssh.exe");
    if system.is_file() {
        return system;
    }
    super::find_program("ssh.exe").unwrap_or(system)
}

impl Window {
    /// Applies Relay's embedded icon to this window even when it has no focus.
    pub fn set_taskbar_icon(self) {
        // winresource's set_icon embeds the icon group at resource ID 1.
        const RELAY_ICON: u16 = 1;
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            if module.is_null() {
                return;
            }
            let icon = LoadImageW(
                module,
                RELAY_ICON as usize as *const u16,
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            );
            if !icon.is_null() {
                SendMessageW(self.hwnd(), WM_SETICON, ICON_BIG as usize, icon as LPARAM);
            }
        }
    }

    /// Keeps the native caption and its controls in the workspace theme.
    pub fn set_theme(self, theme: crate::theme::Theme) {
        let colors = theme.colors();
        let colorref = |c: eframe::egui::Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
        for (attribute, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!theme.is_light())),
            (DWMWA_CAPTION_COLOR, colorref(colors.bg)),
            (DWMWA_TEXT_COLOR, colorref(colors.text)),
        ] {
            // Older Windows versions ignore attributes they do not support.
            unsafe {
                DwmSetWindowAttribute(
                    self.hwnd(),
                    attribute as u32,
                    (&value as *const u32).cast(),
                    std::mem::size_of_val(&value) as u32,
                );
            }
        }
    }

    pub fn from_hwnd(window: HWND) -> Option<Self> {
        let handle = Win32WindowHandle::new(std::num::NonZeroIsize::new(window as isize)?);
        Some(Self {
            window: RawWindowHandle::Win32(handle),
            display: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
        })
    }

    pub fn hwnd(self) -> HWND {
        match self.window {
            RawWindowHandle::Win32(handle) => handle.hwnd.get() as HWND,
            _ => std::ptr::null_mut(),
        }
    }
}

/// Gives keyboard focus back to Relay's window, away from a remote desktop.
pub fn focus(window: Window) {
    unsafe {
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(window.hwnd());
    }
}

fn last_error(message: &str) -> String {
    format!("{message}: {}", std::io::Error::last_os_error())
}

pub(crate) fn bounds(window: HWND, parent: HWND) -> Result<[i32; 4], String> {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(window, &mut rect) == 0 {
            return Err(last_error("Cannot read native window bounds"));
        }
        SetLastError(0);
        if MapWindowPoints(
            std::ptr::null_mut(),
            parent,
            (&mut rect as *mut RECT).cast(),
            2,
        ) == 0
            && GetLastError() != 0
        {
            return Err(last_error("Cannot map native window coordinates"));
        }
        Ok([
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        ])
    }
}

/// Gives keyboard focus to `parent` if `window` or one of its children has it. Windows keeps
/// focus on a window it hides, so a hidden remote desktop would otherwise swallow typing.
pub(crate) fn release_focus(window: HWND, parent: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    unsafe {
        let focused = GetFocus();
        if !focused.is_null() && (focused == window || IsChild(window, focused) != 0) {
            SetFocus(parent);
        }
    }
}

/// Whether `window` or one of its children has keyboard focus, with Relay in front. The
/// foreground thread's focus counts, whichever of Relay's threads owns the window.
pub(crate) fn has_focus(window: HWND) -> bool {
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        GetGUIThreadInfo(0, &mut info) != 0
            && !info.hwndFocus.is_null()
            && (info.hwndFocus == window || IsChild(window, info.hwndFocus) != 0)
    }
}

/// Gives keyboard focus to the window inside `window` that takes a remote desktop's typing,
/// the RDP control's input window, or to `window` itself when there is none.
pub(crate) fn focus_input(window: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    unsafe extern "system" fn find(child: HWND, found: LPARAM) -> windows_sys::core::BOOL {
        let mut name = [0u16; 32];
        let length = unsafe { GetClassNameW(child, name.as_mut_ptr(), name.len() as i32) };
        // The class of the RDP control's window that receives keyboard input.
        if String::from_utf16_lossy(&name[..length.max(0) as usize]) == "IHWindowClass" {
            unsafe { *(found as *mut HWND) = child };
            return 0;
        }
        1
    }
    let mut found: HWND = std::ptr::null_mut();
    unsafe {
        EnumChildWindows(window, Some(find), &mut found as *mut HWND as LPARAM);
        SetFocus(if found.is_null() { window } else { found });
    }
}

pub(crate) fn position(window: HWND, parent: HWND, rect: [i32; 4]) -> Result<(), String> {
    if bounds(window, parent)? != rect {
        let [x, y, w, h] = rect;
        unsafe {
            if SetWindowPos(
                window,
                std::ptr::null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOSENDCHANGING,
            ) == 0
            {
                return Err(last_error("Cannot position the RDP viewport"));
            }
        }
    }
    Ok(())
}

/// Brings the top-level window holding `window` to the front and makes it the active one.
pub(crate) fn activate(window: HWND) {
    unsafe {
        let top = GetAncestor(window, GA_ROOT);
        if !top.is_null() {
            SetForegroundWindow(top);
        }
    }
}

/// The size in pixels of the monitor `window` is on.
pub(crate) fn monitor_size(window: HWND) -> Option<(i32, i32)> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    unsafe {
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcMonitor;
        Some((r.right - r.left, r.bottom - r.top))
    }
}

/// Cuts `holes` out of a child window so Relay's own overlays drawn beneath it show through.
/// Rectangles are `[x, y, width, height]` in the window's client coordinates; none restores
/// the full window.
pub(crate) fn clip(window: HWND, size: [i32; 2], holes: &[[i32; 4]]) -> Result<(), String> {
    use windows_sys::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
    };
    unsafe {
        if holes.is_empty() {
            if SetWindowRgn(window, std::ptr::null_mut(), 1) == 0 {
                return Err(last_error("Cannot restore the RDP viewport"));
            }
            return Ok(());
        }
        let region = CreateRectRgn(0, 0, size[0], size[1]);
        for &[x, y, w, h] in holes {
            let hole = CreateRectRgn(x, y, x + w, y + h);
            CombineRgn(region, region, hole, RGN_DIFF);
            DeleteObject(hole);
        }
        // On success Windows owns the region.
        if SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
            return Err(last_error("Cannot clip the RDP viewport"));
        }
    }
    Ok(())
}

/// Finds a top-level window of this process by its exact title, skipping `known` ones.
pub fn find_window(title: &str, known: &[Window]) -> Option<Window> {
    struct Search {
        title: Vec<u16>,
        text: Vec<u16>,
        known: Vec<HWND>,
        found: Option<HWND>,
    }
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> windows_sys::core::BOOL {
        let search = unsafe { &mut *(search as *mut Search) };
        let mut process = 0;
        unsafe {
            GetWindowThreadProcessId(window, &mut process);
            if process != std::process::id() || search.known.contains(&window) {
                return 1;
            }
            let len = GetWindowTextW(window, search.text.as_mut_ptr(), search.text.len() as i32);
            if search.text[..len as usize] == search.title[..] {
                search.found = Some(window);
                return 0;
            }
        }
        1
    }
    let title: Vec<_> = title.encode_utf16().collect();
    let mut search = Search {
        // Leave room for one extra character and the terminator so a longer title cannot match.
        text: vec![0; title.len() + 2],
        title,
        known: known.iter().map(|w| w.hwnd()).collect(),
        found: None,
    };
    unsafe {
        EnumWindows(Some(each), &mut search as *mut Search as LPARAM);
    }
    search.found.and_then(Window::from_hwnd)
}

static MAIN: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
static PENDING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static CONTEXT: std::sync::OnceLock<eframe::egui::Context> = std::sync::OnceLock::new();

fn command(key: u16, ctrl: bool, alt: bool) -> Option<Command> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_HOME, VK_NEXT, VK_PRIOR};
    if !(ctrl && alt) {
        return None;
    }
    match key {
        VK_PRIOR => Some(Command::PreviousTab),
        VK_NEXT => Some(Command::NextTab),
        VK_HOME => Some(Command::Release),
        _ => None,
    }
}

/// Watches for Ctrl+Alt+PageUp/PageDown/Home while a remote desktop inside Relay has focus.
/// A low-level hook sees these keys before the RDP control, whichever thread owns its input.
pub fn install_shortcuts(main: Window, ctx: eframe::egui::Context) {
    let main = main.hwnd();
    if main.is_null() || CONTEXT.set(ctx).is_err() {
        return;
    }
    MAIN.store(main, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), std::ptr::null_mut(), 0);
        // Focus moving into or between remote desktops sends Relay's window nothing; waking it
        // lets it see which side of a pair has the keyboard.
        windows_sys::Win32::UI::Accessibility::SetWinEventHook(
            EVENT_OBJECT_FOCUS,
            EVENT_OBJECT_FOCUS,
            std::ptr::null_mut(),
            Some(focus_moved),
            std::process::id(),
            0,
            WINEVENT_OUTOFCONTEXT,
        );
    }
}

unsafe extern "system" fn focus_moved(
    _hook: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Takes the shortcut pressed since the last call.
pub fn take_command() -> Option<Command> {
    match PENDING.swap(0, std::sync::atomic::Ordering::Relaxed) {
        1 => Some(Command::PreviousTab),
        2 => Some(Command::NextTab),
        3 => Some(Command::Release),
        _ => None,
    }
}

/// Whether a child of Relay's window, such as a remote desktop, has keyboard focus.
fn remote_focused() -> bool {
    let main = MAIN.load(std::sync::atomic::Ordering::Relaxed);
    unsafe {
        if main.is_null() || GetForegroundWindow() != main {
            return false;
        }
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let thread = GetWindowThreadProcessId(main, std::ptr::null_mut());
        GetGUIThreadInfo(thread, &mut info) != 0
            && !info.hwndFocus.is_null()
            && info.hwndFocus != main
            && IsChild(main, info.hwndFocus) != 0
    }
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU};
    if code == HC_ACTION as i32 {
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let down = |key| unsafe { GetAsyncKeyState(key as i32) } < 0;
        if let Some(command) = command(info.vkCode as u16, down(VK_CONTROL), down(VK_MENU))
            && remote_focused()
        {
            if info.flags & LLKHF_UP == 0 {
                PENDING.store(command as u8 + 1, std::sync::atomic::Ordering::Relaxed);
                if let Some(ctx) = CONTEXT.get() {
                    ctx.request_repaint();
                }
            }
            // Swallow both key edges so the remote desktop never sees the shortcut.
            return 1;
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_HOME, VK_NEXT, VK_PRIOR, VK_TAB};

    #[test]
    fn taskbar_icon_is_set_on_an_inactive_window_with_a_long_title() {
        let title = format!("{} · Relay", "Connection".repeat(60));
        let caption: Vec<u16> = title.encode_utf16().chain([0]).collect();
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                caption.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let found = find_window(&title, &[]);
            let icon = found.map(|window| {
                window.set_taskbar_icon();
                SendMessageW(hwnd, WM_GETICON, ICON_BIG as usize, 0)
            });
            DestroyWindow(hwnd);
            assert_eq!(found.map(Window::hwnd), Some(hwnd));
            assert_ne!(icon, Some(0), "Relay's embedded icon was not assigned");
        }
    }

    #[test]
    fn native_titlebar_switches_between_light_and_dark_themes() {
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            let window = Window::from_hwnd(hwnd).expect("cannot create test window");
            let attribute = |kind| {
                let mut value = 0u32;
                let result = DwmGetWindowAttribute(
                    hwnd,
                    kind as u32,
                    (&mut value as *mut u32).cast(),
                    std::mem::size_of_val(&value) as u32,
                );
                (result >= 0).then_some(value)
            };
            // Older Windows versions keep their native appearance instead.
            if attribute(DWMWA_USE_IMMERSIVE_DARK_MODE).is_some() {
                for theme in crate::theme::Theme::ALL {
                    window.set_theme(theme);
                    assert_eq!(
                        attribute(DWMWA_USE_IMMERSIVE_DARK_MODE),
                        Some(u32::from(!theme.is_light())),
                        "{theme:?}"
                    );
                }
            } else {
                eprintln!("skipping dark title bar assertions: Windows does not support them");
            }
            DestroyWindow(hwnd);
        }
    }

    #[test]
    fn clipping_cuts_holes_and_restores() {
        use windows_sys::Win32::Graphics::Gdi::{
            CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion,
        };
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let window = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!window.is_null());
            clip(window, [400, 300], &[[300, 250, 90, 40]]).unwrap();
            let region = CreateRectRgn(0, 0, 0, 0);
            assert_ne!(GetWindowRgn(window, region), 0);
            assert_ne!(
                PtInRegion(region, 10, 10),
                0,
                "outside the hole stays visible"
            );
            assert_eq!(PtInRegion(region, 320, 260), 0, "the hole is cut out");
            clip(window, [400, 300], &[]).unwrap();
            assert_eq!(GetWindowRgn(window, region), 0, "no region after restoring");
            DeleteObject(region);
            DestroyWindow(window);
        }
    }
    #[test]
    fn shortcuts_need_ctrl_and_alt() {
        assert_eq!(command(VK_PRIOR, true, true), Some(Command::PreviousTab));
        assert_eq!(command(VK_NEXT, true, true), Some(Command::NextTab));
        assert_eq!(command(VK_HOME, true, true), Some(Command::Release));
        assert_eq!(command(VK_NEXT, true, false), None);
        assert_eq!(command(VK_HOME, false, true), None);
        assert_eq!(command(VK_TAB, true, true), None);
        assert!(!remote_focused(), "no Relay window is registered in tests");
    }
}
