//! The main window. Windows keeps its real resizable frame (edges, shadow, snapping);
//! only the title bar is removed, so the toolbar sits at the very top. The window
//! paints its own background, which is all an empty tab shows.

use crate::{browser, engine, toolbar};
use std::cell::Cell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    InvalidateRect, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Runs a boxed `browser::Action` (see `post_action`).
const WM_ACTION: u32 = WM_APP + 20;
const WM_RESTORE_FOCUS: u32 = WM_APP + 21;
/// A page copy can go back on the clipboard (see `clipboard::put_back`).
pub const WM_CLIPBOARD_BACK: u32 = WM_APP + 22;

pub const SLEEP_TIMER: usize = 1;
pub const ENGINE_TIMER: usize = 2;
pub const QUIT_TIMER: usize = 3;
pub const KEEPASS_TIMER: usize = 4;
pub const UPGRADE_TIMER: usize = 5;
pub const CLIPBOARD_TIMER: usize = 6;
pub const DOWNLOAD_TIMER: usize = 7;
pub const CYCLE_TIMER: usize = 8;
pub const UBLOCK_TIMER: usize = 9;
pub const PERMISSION_TIMER: usize = 10;
pub const FREEZE_TIMER: usize = 11;
pub const COPY_TIMER: usize = 12;
pub const RECOVERY_TIMER: usize = 13;
pub const DOWNLOAD_POLL_TIMER: usize = 14;
/// Looks again at a page back from full screen, held hidden (see `browser::check_held`).
pub const HELD_TIMER: usize = 15;
/// Checks on an update being looked for, downloaded or unpacked (see `update`).
pub const UPDATE_TIMER: usize = 16;
/// Each tab's sound-stop timer: this plus the tab's id (see `browser::audio_changed`).
pub const QUIET_TIMERS: usize = 1 << 16;
/// Each sleeping tab's last-call timer for its page to close (see `browser::sleep_view`).
pub const SLEEP_TIMERS: usize = 1 << 20;

const MIN_WIDTH: i32 = 720;
const MIN_HEIGHT: i32 = 480;

thread_local! {
    static MAIN: Cell<isize> = const { Cell::new(0) };
    /// Placement and style to restore when fullscreen ends.
    static SAVED: Cell<Option<(WINDOWPLACEMENT, isize)>> = const { Cell::new(None) };
}

pub fn hwnd() -> HWND {
    HWND(MAIN.get() as *mut _)
}

/// Leaves the window out of screenshots, recordings and screen sharing, or puts it back.
pub fn hide_from_capture(hide: bool) {
    let affinity = if hide {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd(), affinity);
    }
    crate::pip::match_capture();
    crate::glance::match_capture();
    crate::panel::match_capture();
    crate::notes::match_capture();
}

/// Gives `window` the main window's capture setting.
pub fn copy_capture(window: HWND) {
    unsafe {
        let mut affinity = 0;
        if GetWindowDisplayAffinity(hwnd(), &mut affinity).is_ok() {
            let _ = SetWindowDisplayAffinity(window, WINDOW_DISPLAY_AFFINITY(affinity));
        }
    }
}

pub fn is_fullscreen() -> bool {
    SAVED.with(|saved| saved.get().is_some())
}

fn scaled(dpi: u32, value: i32) -> i32 {
    value * dpi as i32 / 96
}

/// The resize band along the top edge, which has no real frame above it.
pub fn resize_band(dpi: u32) -> i32 {
    unsafe {
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

pub fn create() -> Result<HWND, String> {
    unsafe {
        let instance = GetModuleHandleW(None)
            .map_err(|error| format!("Could not read the module handle: {error}"))?;
        let icon = LoadIconW(
            Some(instance.into()),
            PCWSTR(std::ptr::without_provenance(1)),
        )
        .unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("FermataWindow"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let dpi = GetDpiForSystem();
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("FermataWindow"),
            w!("Fermata"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scaled(dpi, 1100),
            scaled(dpi, 720),
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|error| format!("Could not create the window: {error}"))?;
        MAIN.set(hwnd.0 as isize);
        // Page copies are noticed so they can be cleared (see `clipboard`).
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
        // Applies the frame without a title bar (see WM_NCCALCSIZE).
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
        Ok(hwnd)
    }
}

pub fn show() {
    unsafe {
        let _ = ShowWindow(hwnd(), SW_SHOWNORMAL);
    }
}

/// Shows the window over the others, restored if it was minimized.
pub fn bring_to_front() {
    unsafe {
        if IsIconic(hwnd()).as_bool() {
            let _ = ShowWindow(hwnd(), SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd());
    }
}

/// Marks a link sent by another start of Fermata (see `main`).
pub const OPEN_LINK: usize = 0x5354_4C4C;

/// A web address sent with `WM_COPYDATA`, if that is what the message carries.
unsafe fn sent_link(lparam: LPARAM) -> Option<String> {
    let data = (lparam.0 as *const COPYDATASTRUCT).as_ref()?;
    if data.dwData != OPEN_LINK || data.lpData.is_null() || data.cbData > 64 * 1024 {
        return None;
    }
    let units = std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2);
    let text = String::from_utf16(units).ok()?;
    crate::browser::web_link(&text)
}

pub fn run_loop() {
    unsafe {
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Queues an action for the message loop, so it never runs inside another handler.
pub fn post_action(action: browser::Action) {
    let raw = Box::into_raw(Box::new(action));
    unsafe {
        if PostMessageW(Some(hwnd()), WM_ACTION, WPARAM(0), LPARAM(raw as isize)).is_err() {
            drop(Box::from_raw(raw));
        }
    }
}

/// Names a window (what Alt+Tab and screen readers say), if its name changed.
pub fn rename(window: HWND, name: &str) {
    let length = unsafe { GetWindowTextLengthW(window) }.max(0) as usize;
    let mut current = vec![0u16; length + 1];
    let copied = unsafe { GetWindowTextW(window, &mut current) }.max(0) as usize;
    if String::from_utf16_lossy(&current[..copied]) != name {
        unsafe {
            let _ = SetWindowTextW(window, &windows::core::HSTRING::from(name));
        }
    }
}

/// Opens a file, folder or address as Windows would on a double-click (`parameters`
/// null for none); whether it worked.
pub fn shell_open(target: PCWSTR, parameters: PCWSTR) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    let opened =
        unsafe { ShellExecuteW(None, w!("open"), target, parameters, None, SW_SHOWNORMAL) };
    // ShellExecute reports success with a value above 32.
    opened.0 as isize > 32
}

pub fn set_timer(id: usize, milliseconds: u32) {
    unsafe {
        SetTimer(Some(hwnd()), id, milliseconds.max(1), None);
    }
}

pub fn kill_timer(id: usize) {
    unsafe {
        let _ = KillTimer(Some(hwnd()), id);
    }
}

pub fn repaint() {
    unsafe {
        let _ = InvalidateRect(Some(hwnd()), None, false);
    }
}

pub fn hide() {
    unsafe {
        let _ = ShowWindow(hwnd(), SW_HIDE);
    }
}

pub fn destroy() {
    unsafe {
        let _ = DestroyWindow(hwnd());
    }
}

pub fn minimize() {
    unsafe {
        let _ = ShowWindow(hwnd(), SW_MINIMIZE);
    }
}

pub fn toggle_maximize() {
    unsafe {
        let command = if IsZoomed(hwnd()).as_bool() {
            SW_RESTORE
        } else {
            SW_MAXIMIZE
        };
        let _ = ShowWindow(hwnd(), command);
    }
}

pub fn close() {
    unsafe {
        let _ = PostMessageW(Some(hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn is_maximized() -> bool {
    unsafe { IsZoomed(hwnd()).as_bool() }
}

pub fn client_rect() -> RECT {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd(), &mut rect);
    }
    rect
}

/// Covers the whole monitor with the window, or restores it.
pub fn set_fullscreen(on: bool) {
    let hwnd = hwnd();
    unsafe {
        if on && !is_fullscreen() {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ = GetWindowPlacement(hwnd, &mut placement);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            SAVED.set(Some((placement, style)));
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            );
            let popup = (style & !(WS_OVERLAPPEDWINDOW.0 as isize)) | WS_POPUP.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, popup);
            let area = monitor.rcMonitor;
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
            );
        } else if !on {
            let Some((placement, style)) = SAVED.take() else {
                return;
            };
            SetWindowLongPtrW(hwnd, GWL_STYLE, style);
            let _ = SetWindowPlacement(hwnd, &placement);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            );
        }
    }
}

fn client_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xffff) as u16 as i16 as i32,
        y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_NCCALCSIZE if wparam.0 != 0 => {
            // Keeps the side and bottom frame but no title bar: the client area starts at
            // the window's top edge. A maximized window extends past the screen by the
            // frame width, so its top is moved back onto the screen.
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            let top = params.rgrc[0].top;
            DefWindowProcW(hwnd, message, wparam, lparam);
            params.rgrc[0].top = top;
            if IsZoomed(hwnd).as_bool() {
                params.rgrc[0].top += resize_band(GetDpiForWindow(hwnd));
            }
            return LRESULT(0);
        }
        // The mouse's back (1) and forward (2) buttons over Fermata's own parts (the toolbar
        // passes them up); in a page the engine answers them.
        WM_APPCOMMAND => {
            let command = ((lparam.0 as usize >> 16) & 0x0fff) as u32;
            if command == 1 || command == 2 {
                crate::browser::history_step(None, command == 2, false);
                return LRESULT(1);
            }
        }
        WM_NCHITTEST => {
            let hit = DefWindowProcW(hwnd, message, wparam, lparam);
            if hit.0 != HTCLIENT as isize || IsZoomed(hwnd).as_bool() || is_fullscreen() {
                return hit;
            }
            let mut point = POINT {
                x: (lparam.0 & 0xffff) as u16 as i16 as i32,
                y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut point);
            let band = resize_band(GetDpiForWindow(hwnd));
            if point.y < band {
                let width = client_rect().right;
                let code = if point.x < band * 2 {
                    HTTOPLEFT
                } else if point.x >= width - band * 2 {
                    HTTOPRIGHT
                } else {
                    HTTOP
                };
                return LRESULT(code as isize);
            }
            return hit;
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96);
            info.ptMinTrackSize = POINT {
                x: scaled(dpi, MIN_WIDTH),
                y: scaled(dpi, MIN_HEIGHT),
            };
            return LRESULT(0);
        }
        WM_SIZE => {
            // 1 is SIZE_MINIMIZED; 0 and 2 restored and maximized.
            match wparam.0 {
                1 => browser::minimized(true),
                0 | 2 => browser::minimized(false),
                _ => {}
            }
            toolbar::resize();
            browser::resize_views();
            return LRESULT(0);
        }
        WM_MOVE => {
            browser::window_moved();
        }
        WM_DPICHANGED => {
            let suggested = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            return LRESULT(0);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            // Light or dark for apps ("ImmersiveColorSet"), or high contrast.
            toolbar::theme_changed();
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = CreateSolidBrush(toolbar::background());
            FillRect(dc, &paint.rcPaint, brush);
            let _ = DeleteObject(brush.into());
            crate::split::paint(dc);
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        // The window itself only shows between and behind pages: the line of a split
        // and empty split pages.
        WM_SETCURSOR if (lparam.0 & 0xffff) as u32 == HTCLIENT => {
            let mut point = POINT::default();
            if GetCursorPos(&mut point).is_ok()
                && ScreenToClient(hwnd, &mut point).as_bool()
                && crate::split::cursor_at(point)
            {
                return LRESULT(1);
            }
        }
        WM_LBUTTONDOWN => {
            crate::split::press(client_point(lparam));
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            crate::split::drag(client_point(lparam));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            crate::split::release();
            return LRESULT(0);
        }
        // Leaving for another app: kept sign-ins are saved (see `keep::save_soon`).
        WM_ACTIVATEAPP if wparam.0 == 0 => crate::keep::save_soon(),
        WM_SETFOCUS => {
            // Activating the window (Alt+Tab, taskbar) focuses the bare window; focus
            // moves on to the page or the address box once activation is done.
            let _ = PostMessageW(Some(hwnd), WM_RESTORE_FOCUS, WPARAM(0), LPARAM(0));
        }
        WM_CLIPBOARD_BACK => {
            crate::clipboard::put_back();
            return LRESULT(0);
        }
        WM_RESTORE_FOCUS => {
            if GetFocus() == hwnd {
                browser::restore_focus();
            }
            return LRESULT(0);
        }
        WM_ACTION => {
            let action = Box::from_raw(lparam.0 as *mut browser::Action);
            browser::perform(*action);
            return LRESULT(0);
        }
        WM_HOTKEY if wparam.0 == crate::pip::OVERLAY_HOTKEY as usize => {
            crate::pip::overlay_off();
            return LRESULT(0);
        }
        WM_TIMER => {
            match wparam.0 {
                SLEEP_TIMER => browser::sleep_timer(),
                ENGINE_TIMER => engine::stop_timer(),
                QUIT_TIMER => destroy(),
                KEEPASS_TIMER => crate::keepass::poll(),
                UPGRADE_TIMER => crate::privacy::upgrade_timed_out(),
                CLIPBOARD_TIMER => crate::clipboard::clear(),
                DOWNLOAD_TIMER => crate::privacy::ask_downloads(),
                CYCLE_TIMER => browser::cycle_timer(),
                UBLOCK_TIMER => crate::ublock::poll(),
                UPDATE_TIMER => crate::update::poll(),
                PERMISSION_TIMER => crate::privacy::ask_permissions(),
                FREEZE_TIMER => browser::freeze_timer(),
                COPY_TIMER => crate::privacy::collect_copy(),
                RECOVERY_TIMER => crate::recovery::write(),
                DOWNLOAD_POLL_TIMER => crate::privacy::check_downloads(),
                HELD_TIMER => browser::check_held(),
                id if id >= SLEEP_TIMERS => browser::slept((id - SLEEP_TIMERS) as u64),
                id if id >= QUIET_TIMERS => browser::quiet_timer((id - QUIET_TIMERS) as u64),
                _ => {}
            }
            return LRESULT(0);
        }
        WM_CLIPBOARDUPDATE => crate::clipboard::changed(),
        WM_COPYDATA => {
            return LRESULT(match sent_link(lparam) {
                Some(link) => {
                    browser::run(browser::Action::OpenLink(link));
                    1
                }
                None => 0,
            });
        }
        WM_CLOSE => {
            if crate::privacy::may_close() {
                browser::shutdown();
            }
            return LRESULT(0);
        }
        // Windows is ending: no question about running downloads holds it up.
        WM_QUERYENDSESSION => return LRESULT(1),
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                crate::session_ending();
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

/// Whether Windows is set to light colours for apps (Settings → Personalization →
/// Colors). Dark when it cannot be read.
pub fn apps_use_light_theme() -> bool {
    registry_number(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("AppsUseLightTheme"),
    ) == Some(1)
}

/// A number setting of the Windows user (under `HKEY_CURRENT_USER`).
pub fn registry_number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value = 0u32;
    let mut size = 4u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut std::ffi::c_void),
            Some(&mut size),
        )
    };
    result.is_ok().then_some(value)
}

/// Draws all of Fermata's windows again (the main window with the toolbar and lists,
/// the link preview, picture in picture).
pub fn redraw_all() {
    use windows::Win32::Graphics::Gdi::{
        RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    };
    use windows::Win32::System::Threading::GetCurrentThreadId;
    unsafe extern "system" fn redraw(hwnd: HWND, _: LPARAM) -> windows::core::BOOL {
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN,
        );
        true.into()
    }
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(redraw), LPARAM(0));
    }
}
