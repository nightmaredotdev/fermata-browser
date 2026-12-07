//! Picture-in-picture for a whole page: one tab shown in a small window that stays above
//! other windows while the main window shows other tabs. The window has no buttons:
//! its top strip moves it, its edges resize it, double-clicking the strip brings the
//! page back as a normal tab, and middle-clicking the strip closes the tab.
//!
//! A page with sound, in a window made short, gives way to a small player: play or
//! pause, the volume, and mute. The page stays loaded and keeps playing.

use crate::{
    browser::{self, Action},
    state, toolbar, window,
};
use std::cell::Cell;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    InvalidateRect, MonitorFromWindow, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The strip along the top that moves the window and shows the tab, at 100% scale.
const STRIP: i32 = 28;
/// The frame around the page that resizes the window, at 100% scale.
const EDGE: i32 = 5;
/// The page's first size, at 100% scale.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 300;
/// The first position: this far from the bottom-right corner of the screen.
const MARGIN: i32 = 24;
const MIN_WIDTH: i32 = 220;
const MIN_HEIGHT: i32 = 140;
/// A page with sound in a window shorter than this shows the player instead.
const PLAYER_BELOW: i32 = 140;
/// The shortest the window gets with the player.
const PLAYER_MIN_HEIGHT: i32 = 84;
const WM_LAYOUT: u32 = WM_APP + 1;
const FLASH_TIMER: usize = 1;
const FLASH_FOR_MS: u32 = 1200;

thread_local! {
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    /// Where the window last was, in screen pixels; kept only until Still closes.
    static PLACE: Cell<Option<RECT>> = const { Cell::new(None) };
    /// Whether the player shows instead of the page.
    static PLAYER: Cell<bool> = const { Cell::new(false) };
    /// The page's volume in percent, once read.
    static VOLUME: Cell<Option<u32>> = const { Cell::new(None) };
    /// Whether the strip shows the volume in place of the title for a moment.
    static FLASH: Cell<bool> = const { Cell::new(false) };
    static ZONES: Cell<toolbar::PlayerZones> = const { Cell::new(toolbar::PlayerZones {
        play: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        slider: RECT { left: 0, top: 0, right: 0, bottom: 0 },
        label: RECT { left: 0, top: 0, right: 0, bottom: 0 },
    }) };
    /// Set while the volume slider is dragged.
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
}

pub fn hwnd() -> Option<HWND> {
    let hwnd = WINDOW.get();
    (hwnd != 0).then_some(HWND(hwnd as *mut _))
}

fn scaled(hwnd: HWND, value: i32) -> i32 {
    value * unsafe { GetDpiForWindow(hwnd) }.max(96) as i32 / 96
}

/// The window, opened (without taking the focus) if it is not open yet.
pub fn open() -> Option<HWND> {
    if let Some(hwnd) = hwnd() {
        return Some(hwnd);
    }
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("StillPip"),
            ..Default::default()
        };
        // Fails harmlessly once the class is registered.
        RegisterClassExW(&class);
        let place = PLACE.get().unwrap_or_else(first_place);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("StillPip"),
            w!("Still"),
            WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN,
            place.left,
            place.top,
            place.right - place.left,
            place.bottom - place.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        WINDOW.set(hwnd.0 as isize);
        match_capture();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Some(hwnd)
    }
}

/// Closes the window, remembering where it was.
pub fn close() {
    let Some(hwnd) = hwnd() else {
        return;
    };
    remember_place(hwnd);
    WINDOW.set(0);
    PLAYER.set(false);
    VOLUME.set(None);
    FLASH.set(false);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

fn remember_place(hwnd: HWND) {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        PLACE.set(Some(rect));
    }
}

/// The bottom-right corner of the screen the main window is on.
fn first_place() -> RECT {
    let main = window::hwnd();
    let s = |value| scaled(main, value);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    let area = info.rcWork;
    let width = s(WIDTH) + 2 * s(EDGE);
    let height = s(HEIGHT) + s(STRIP) + s(EDGE);
    RECT {
        left: area.right - s(MARGIN) - width,
        top: area.bottom - s(MARGIN) - height,
        right: area.right - s(MARGIN),
        bottom: area.bottom - s(MARGIN),
    }
}

/// Where the page goes inside the window: nowhere while the player shows.
pub fn page_rect() -> RECT {
    let area = area();
    if PLAYER.get() {
        return RECT {
            right: area.left,
            bottom: area.top,
            ..area
        };
    }
    area
}

/// The window below the strip, inside the edges.
fn area() -> RECT {
    let Some(hwnd) = hwnd() else {
        return RECT::default();
    };
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rect);
    }
    RECT {
        left: rect.left + scaled(hwnd, EDGE),
        top: rect.top + scaled(hwnd, STRIP),
        right: rect.right - scaled(hwnd, EDGE),
        bottom: rect.bottom - scaled(hwnd, EDGE),
    }
}

/// Redraws the strip, after the tab's title, loading or sound changed (which may also
/// bring the player in or out). Posted, so it is safe to call from anywhere.
pub fn repaint() {
    if let Some(hwnd) = hwnd() {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_LAYOUT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Whether the page has sound: playing, paused, muted, or heard in the last minute (so
/// a pause between songs does not bring the page back).
fn has_sound() -> bool {
    state::with(|browser| {
        let id = browser.pip?;
        let tab = browser.tabs.iter().find(|tab| tab.id == id)?;
        let recent = tab
            .heard
            .is_some_and(|heard| heard.elapsed() < Duration::from_secs(60));
        Some(tab.audible || tab.paused || tab.muted || recent)
    })
    .flatten()
    .unwrap_or(false)
}

/// Shows the player or the page, whichever the window's height and the page's sound
/// call for.
fn update_layout(hwnd: HWND) {
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let player = has_sound() && client.bottom < scaled(hwnd, PLAYER_BELOW);
    if PLAYER.replace(player) != player {
        browser::resize_views();
        if player {
            browser::read_pip_volume();
        }
    }
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// The page's volume changed: the player shows it, and with `flash` the strip shows it
/// for a moment in place of the title.
pub fn show_volume(percent: u32, flash: bool) {
    VOLUME.set(Some(percent));
    let Some(hwnd) = hwnd() else {
        return;
    };
    unsafe {
        if flash && !PLAYER.get() {
            FLASH.set(true);
            SetTimer(Some(hwnd), FLASH_TIMER, FLASH_FOR_MS, None);
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// The page's volume in percent, if read.
pub fn volume() -> Option<u32> {
    VOLUME.get()
}

/// Sets the volume from where the slider was pressed or dragged to, in steps of 5%.
fn slide_to(x: i32) {
    let slider = ZONES.get().slider;
    let inset = (slider.bottom - slider.top) / 4;
    let width = (slider.right - slider.left - 2 * inset).max(1);
    let fraction = f64::from((x - slider.left - inset).clamp(0, width)) / f64::from(width);
    let percent = ((fraction * 20.0).round() * 5.0).max(10.0) as u32;
    if VOLUME.get() == Some(percent) {
        return;
    }
    VOLUME.set(Some(percent));
    if let Some(id) = browser::pip_tab() {
        browser::run(Action::SetVolume(id, f64::from(percent) / 100.0));
    }
    repaint();
}

fn inside(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

/// Left out of screenshots and screen sharing whenever the main window is.
pub fn match_capture() {
    let Some(hwnd) = hwnd() else {
        return;
    };
    unsafe {
        let mut affinity = 0;
        if GetWindowDisplayAffinity(window::hwnd(), &mut affinity).is_ok() {
            let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(affinity));
        }
    }
}

fn hit_test(hwnd: HWND, lparam: LPARAM) -> u32 {
    let mut point = POINT {
        x: (lparam.0 & 0xffff) as u16 as i16 as i32,
        y: ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32,
    };
    let mut client = RECT::default();
    unsafe {
        let _ = ScreenToClient(hwnd, &mut point);
        let _ = GetClientRect(hwnd, &mut client);
    }
    let band = scaled(hwnd, EDGE);
    let left = point.x < band;
    let right = point.x >= client.right - band;
    let top = point.y < band;
    let bottom = point.y >= client.bottom - band;
    match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, ..) => HTLEFT,
        (_, true, ..) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (.., true) => HTBOTTOM,
        // The sound controls in the strip are clicked, not dragged.
        _ if point.y < scaled(hwnd, STRIP) && !toolbar::pip_sound_at(point.x, point.y) => HTCAPTION,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // No frame drawn: the whole window is client area, and the edges resize it.
        WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
        WM_NCHITTEST => return LRESULT(hit_test(hwnd, lparam) as isize),
        // Windows would otherwise paint its old frame over the edges when the window is
        // activated or deactivated.
        WM_NCPAINT => return LRESULT(0),
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCLBUTTONDBLCLK if wparam.0 == HTCAPTION as usize => {
            if let Some(id) = browser::pip_tab() {
                browser::run(Action::Activate(id));
            }
            return LRESULT(0);
        }
        WM_LAYOUT => {
            update_layout(hwnd);
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == FLASH_TIMER => {
            let _ = KillTimer(Some(hwnd), FLASH_TIMER);
            FLASH.set(false);
            let _ = InvalidateRect(Some(hwnd), None, false);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN if PLAYER.get() => {
            let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
            let zones = ZONES.get();
            if let Some(id) = browser::pip_tab() {
                if inside(&zones.play, x, y) {
                    browser::run(Action::TogglePlay(id));
                } else if inside(&zones.label, x, y) {
                    browser::run(Action::ToggleMute(Some(id)));
                } else if inside(&zones.slider, x, y) {
                    DRAGGING.set(true);
                    SetCapture(hwnd);
                    slide_to(x);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE if DRAGGING.get() => {
            slide_to((lparam.0 & 0xffff) as u16 as i16 as i32);
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => DRAGGING.set(false),
        WM_LBUTTONUP | WM_RBUTTONUP => {
            if DRAGGING.replace(false) {
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            let x = (lparam.0 & 0xffff) as u16 as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
            // Right-clicking the player mutes, like right-clicking the sound bars.
            if message == WM_RBUTTONUP && PLAYER.get() && y >= scaled(hwnd, STRIP) {
                if let Some(id) = browser::pip_tab() {
                    browser::run(Action::ToggleMute(Some(id)));
                }
                return LRESULT(0);
            }
            toolbar::pip_sound_click(x, y, message == WM_RBUTTONUP);
            return LRESULT(0);
        }
        WM_NCMBUTTONUP if wparam.0 == HTCAPTION as usize => {
            if let Some(id) = browser::pip_tab() {
                browser::run(Action::Close(id));
            }
            return LRESULT(0);
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            // With sound, the window may be made as short as the player.
            let height = if has_sound() {
                PLAYER_MIN_HEIGHT
            } else {
                MIN_HEIGHT
            };
            info.ptMinTrackSize = POINT {
                x: scaled(hwnd, MIN_WIDTH),
                y: scaled(hwnd, height),
            };
            return LRESULT(0);
        }
        WM_SIZE => {
            update_layout(hwnd);
            browser::resize_views();
            return LRESULT(0);
        }
        WM_MOVE => browser::window_moved(),
        WM_EXITSIZEMOVE => remember_place(hwnd),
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
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = CreateSolidBrush(toolbar::background());
            FillRect(dc, &paint.rcPaint, brush);
            let _ = DeleteObject(brush.into());
            let mut strip = RECT::default();
            let _ = GetClientRect(hwnd, &mut strip);
            strip.bottom = scaled(hwnd, STRIP);
            let dpi = GetDpiForWindow(hwnd).max(96);
            let flash = FLASH
                .get()
                .then(|| VOLUME.get().map(|volume| format!("Volume {volume}%")))
                .flatten();
            toolbar::paint_pip_strip(dc, strip, flash, dpi);
            if PLAYER.get() {
                ZONES.set(toolbar::paint_pip_player(dc, area(), VOLUME.get(), dpi));
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        // Alt+F4 brings the page back rather than closing the tab.
        WM_CLOSE => {
            if let Some(id) = browser::pip_tab() {
                browser::run(Action::Activate(id));
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
