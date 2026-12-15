//! Picture-in-picture for a whole page: one tab shown in a small window that stays above
//! other windows while the main window shows other tabs. The window has no buttons:
//! its top strip moves it, its edges resize it, double-clicking the strip brings the
//! page back as a normal tab, and middle-clicking the strip puts it back without
//! showing it.
//!
//! A page with sound, in a window made short, gives way to a small player: the title
//! (in the strip), artist and site as the page gives them to the system's media
//! controls, a progress bar that seeks, previous / play or pause / next, the volume, and
//! mute. The page stays loaded and keeps playing.

use crate::privacy::NowPlaying;
use crate::{
    browser::{self, Action},
    state, toolbar, window,
};
use std::cell::{Cell, RefCell};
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
const PLAYER_BELOW: i32 = 180;
/// The shortest the window gets with the player.
const PLAYER_MIN_HEIGHT: i32 = 132;
const WM_LAYOUT: u32 = WM_APP + 1;
const FLASH_TIMER: usize = 1;
const FLASH_FOR_MS: u32 = 1200;
/// While the player shows, what plays is read again this often.
const POLL_TIMER: usize = 2;
const POLL_MS: u32 = 1000;
/// The window goes over another one coming to the front at once, and again this long
/// after: games often make their window "always on top" only once it shows.
const RAISE_TIMER: usize = 3;
/// Moves the loading line under the strip while the page loads.
const LOAD_TIMER: usize = 4;
const RAISE_AGAIN_MS: u32 = 1000;

const NO_RECT: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

thread_local! {
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    /// The notice of windows coming to the front, while the window is open.
    static FRONT_HOOK: Cell<isize> = const { Cell::new(0) };
    /// Where the window last was, in screen pixels; kept only until Fermata closes.
    static PLACE: Cell<Option<RECT>> = const { Cell::new(None) };
    /// Whether the player shows instead of the page.
    static PLAYER: Cell<bool> = const { Cell::new(false) };
    /// The page's volume in percent, once read.
    static VOLUME: Cell<Option<u32>> = const { Cell::new(None) };
    /// Whether the strip shows the volume in place of the title for a moment.
    static FLASH: Cell<bool> = const { Cell::new(false) };
    static ZONES: Cell<toolbar::PlayerZones> = const { Cell::new(toolbar::PlayerZones {
        play: NO_RECT,
        previous: NO_RECT,
        next: NO_RECT,
        progress: NO_RECT,
        slider: NO_RECT,
        label: NO_RECT,
    }) };
    /// Set while the volume slider is dragged.
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    /// Where the progress bar is dragged to (0 to 1), while it is.
    static SEEKING: Cell<Option<f64>> = const { Cell::new(None) };
    /// What the page plays, as last read.
    static NOW: RefCell<Option<NowPlaying>> = const { RefCell::new(None) };
    /// Overlay mode is on (see `overlay_on`).
    static OVERLAY: Cell<bool> = const { Cell::new(false) };
    /// The window lost the focus since overlay mode began: coming back to it ends it.
    static OVERLAY_LEFT: Cell<bool> = const { Cell::new(false) };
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
        // Fermata's icon, for Windows' Alt+Tab.
        let icon = LoadIconW(
            Some(instance.into()),
            windows::core::PCWSTR(std::ptr::without_provenance(1)),
        )
        .unwrap_or_default();
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("FermataPip"),
            ..Default::default()
        };
        // Fails harmlessly once the class is registered.
        RegisterClassExW(&class);
        let place = PLACE.get().unwrap_or_else(first_place);
        // Not a tool window, so Windows' Alt+Tab lists it. That takes a taskbar button
        // too: Windows lists in Alt+Tab only windows the taskbar shows.
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("FermataPip"),
            w!("Fermata"),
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
        name_after_page(hwnd);
        // Always on top is not enough over a full-screen game that is too: among such
        // windows the last one activated is in front. (Nothing shows over a game in
        // exclusive full screen.)
        let hook = windows::Win32::UI::Accessibility::SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(front_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        FRONT_HOOK.set(hook.0 as isize);
        Some(hwnd)
    }
}

/// The id of overlay mode's way back, a key combo registered with Windows while on.
pub const OVERLAY_HOTKEY: i32 = 1;
/// The window's opacity in overlay mode (0 to 255).
const OVERLAY_ALPHA: u8 = 166;

pub fn overlay() -> bool {
    OVERLAY.get()
}

/// Overlay mode: the window turns see-through and clicks pass through it to what is
/// below, while it stays on top. Its way back is `key`, registered with Windows so it
/// works wherever the focus is; the mode starts only if that works, so the window can
/// never be left unreachable. Switching to the window (Alt+Tab, the taskbar), bringing
/// the page back and closing it also end it.
pub fn overlay_on(key: &str) -> Result<(), String> {
    let Some(hwnd) = hwnd() else {
        return Err("No page is in picture-in-picture.".into());
    };
    let Some((vk, mods)) = crate::customization::parse_shortcut(key) else {
        return Err("Overlay mode needs a shortcut to end it.".into());
    };
    use crate::customization::{MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT as ALT, MOD_CONTROL, MOD_NOREPEAT,
        MOD_SHIFT as SHIFT, MOD_WIN,
    };
    let mut held = MOD_NOREPEAT;
    for (bit, flag) in [
        (MOD_CTRL, MOD_CONTROL),
        (MOD_SHIFT, SHIFT),
        (MOD_ALT, ALT),
        (MOD_META, MOD_WIN),
    ] {
        if mods & bit != 0 {
            held |= flag;
        }
    }
    unsafe {
        if RegisterHotKey(
            Some(window::hwnd()),
            OVERLAY_HOTKEY,
            HOT_KEY_MODIFIERS(held.0),
            vk,
        )
        .is_err()
        {
            return Err(format!(
                "Another app uses {key}, which would end overlay mode, so it stays off."
            ));
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            style | (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize,
        );
        let _ = SetLayeredWindowAttributes(
            hwnd,
            windows::Win32::Foundation::COLORREF(0),
            OVERLAY_ALPHA,
            LWA_ALPHA,
        );
    }
    OVERLAY.set(true);
    OVERLAY_LEFT.set(false);
    Ok(())
}

/// Ends overlay mode: the window is solid and takes clicks again.
pub fn overlay_off() {
    if !OVERLAY.replace(false) {
        return;
    }
    unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(
            Some(window::hwnd()),
            OVERLAY_HOTKEY,
        );
        if let Some(hwnd) = hwnd() {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                style & !((WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize),
            );
            let _ = windows::Win32::Graphics::Gdi::RedrawWindow(
                Some(hwnd),
                None,
                None,
                windows::Win32::Graphics::Gdi::RDW_INVALIDATE
                    | windows::Win32::Graphics::Gdi::RDW_FRAME
                    | windows::Win32::Graphics::Gdi::RDW_ALLCHILDREN,
            );
        }
    }
}

/// The window takes its page's title, which Alt+Tab shows.
fn name_after_page(hwnd: HWND) {
    thread_local! {
        static NAMED: RefCell<String> = const { RefCell::new(String::new()) };
    }
    let title = browser::pip_tab()
        .and_then(browser::tab_title)
        .unwrap_or_default();
    if NAMED.with(|named| *named.borrow() != title) {
        unsafe {
            let _ = SetWindowTextW(hwnd, &windows::core::HSTRING::from(title.as_str()));
        }
        NAMED.with(|named| *named.borrow_mut() = title);
    }
}

/// Another window came to the front: the window goes over it (see `RAISE_TIMER`).
unsafe extern "system" fn front_changed(
    _: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    _: u32,
    front: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let Some(hwnd) = hwnd() else {
        return;
    };
    // Fermata's own window coming to the front is not a game, and the window is above
    // it anyway; raising it then holds up the engine moving the keyboard into the page.
    if front != hwnd && front != window::hwnd() {
        raise(hwnd);
        SetTimer(Some(hwnd), RAISE_TIMER, RAISE_AGAIN_MS, None);
    }
}

fn raise(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Closes the window, remembering where it was.
pub fn close() {
    overlay_off();
    let Some(hwnd) = hwnd() else {
        return;
    };
    remember_place(hwnd);
    WINDOW.set(0);
    let hook = FRONT_HOOK.replace(0);
    if hook != 0 {
        unsafe {
            let _ = windows::Win32::UI::Accessibility::UnhookWinEvent(
                windows::Win32::UI::Accessibility::HWINEVENTHOOK(hook as _),
            );
        }
    }
    PLAYER.set(false);
    VOLUME.set(None);
    FLASH.set(false);
    forget_playing();
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Moves the window so its strip sits under the pointer, while a tab torn off the
/// main window is still being dragged; hidden while that drag is back over the main
/// window, where the tab is dropped like any other.
pub fn follow_pointer(point: POINT, shown: bool) {
    let Some(hwnd) = hwnd() else {
        return;
    };
    let mut rect = RECT::default();
    unsafe {
        let _ = ShowWindow(hwnd, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE });
        let _ = GetWindowRect(hwnd, &mut rect);
        let _ = SetWindowPos(
            hwnd,
            None,
            point.x - (rect.right - rect.left) / 2,
            point.y - scaled(hwnd, STRIP) / 2,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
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

/// Whether the player shows in place of the page.
pub fn player_shown() -> bool {
    PLAYER.get()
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
    name_after_page(hwnd);
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let player = has_sound() && client.bottom < scaled(hwnd, PLAYER_BELOW);
    if PLAYER.replace(player) != player {
        browser::player_changed();
        unsafe {
            if player {
                browser::read_pip_volume();
                browser::read_now_playing(true);
                SetTimer(Some(hwnd), POLL_TIMER, POLL_MS, None);
            } else {
                let _ = KillTimer(Some(hwnd), POLL_TIMER);
            }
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

/// What the page plays was read: the player shows it.
pub fn show_playing(now: Option<NowPlaying>) {
    let Some(hwnd) = hwnd() else {
        return;
    };
    if NOW.with(|known| known.replace(now.clone()) != now) {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Forgets what played: the window closed, or holds another tab.
pub fn forget_playing() {
    NOW.with(|now| now.borrow_mut().take());
    SEEKING.set(None);
}

/// Where on the progress bar `x` is, from 0 to 1.
fn progress_at(x: i32) -> f64 {
    let bar = ZONES.get().progress;
    let width = (bar.right - bar.left).max(1);
    f64::from((x - bar.left).clamp(0, width)) / f64::from(width)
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
        // Made active from the keyboard or a click: the keyboard goes to the page.
        WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
            OVERLAY_LEFT.set(OVERLAY.get());
        }
        WM_ACTIVATE => {
            // Switched to from Alt+Tab or the taskbar: wanted to use, not to see through.
            if OVERLAY.get() && OVERLAY_LEFT.get() {
                overlay_off();
            }
            browser::focus_pip();
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == POLL_TIMER => {
            browser::read_now_playing(false);
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == LOAD_TIMER => {
            let mut strip = RECT::default();
            let _ = GetClientRect(hwnd, &mut strip);
            strip.bottom = scaled(hwnd, STRIP);
            let _ = InvalidateRect(Some(hwnd), Some(&strip), false);
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == RAISE_TIMER => {
            let _ = KillTimer(Some(hwnd), RAISE_TIMER);
            raise(hwnd);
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
                    let playing = NOW.with(|now| now.borrow().as_ref().map(|now| now.playing));
                    match playing {
                        Some(playing) => {
                            // Shown at once; the next reading confirms it.
                            NOW.with(|now| {
                                if let Some(now) = now.borrow_mut().as_mut() {
                                    now.playing = !playing;
                                }
                            });
                            browser::pip_play_pause(playing);
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                        None => browser::run(Action::TogglePlay(id)),
                    }
                } else if inside(&zones.previous, x, y) {
                    browser::pip_media_action("previoustrack");
                } else if inside(&zones.next, x, y) {
                    browser::pip_media_action("nexttrack");
                } else if inside(&zones.progress, x, y) {
                    SEEKING.set(Some(progress_at(x)));
                    SetCapture(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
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
        WM_MOUSEMOVE if SEEKING.get().is_some() => {
            SEEKING.set(Some(progress_at((lparam.0 & 0xffff) as u16 as i16 as i32)));
            let _ = InvalidateRect(Some(hwnd), None, false);
            return LRESULT(0);
        }
        WM_LBUTTONUP if SEEKING.get().is_some() => {
            let fraction = progress_at((lparam.0 & 0xffff) as u16 as i16 as i32);
            SEEKING.set(None);
            let _ = ReleaseCapture();
            // Shown at once; the next reading confirms it.
            let duration = NOW.with(|now| {
                let mut now = now.borrow_mut();
                let now = now.as_mut()?;
                let duration = now.duration?;
                now.position = Some(fraction * duration);
                Some(duration)
            });
            if let Some(duration) = duration {
                browser::pip_seek(fraction * duration);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            DRAGGING.set(false);
            SEEKING.set(None);
        }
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
                browser::return_from_pip(id);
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
            // While the player shows, the strip has the title the page gives the
            // system's media controls, if any.
            let label = flash.or_else(|| {
                PLAYER.get().then(|| {
                    NOW.with(|now| {
                        now.borrow()
                            .as_ref()
                            .map(|now| now.title.trim().to_owned())
                            .filter(|title| !title.is_empty())
                    })
                })?
            });
            if toolbar::paint_pip_strip(dc, strip, label, dpi) {
                SetTimer(Some(hwnd), LOAD_TIMER, 50, None);
            } else {
                let _ = KillTimer(Some(hwnd), LOAD_TIMER);
            }
            if PLAYER.get() {
                let area = area();
                let zones = NOW.with(|now| {
                    let now = now.borrow();
                    let view = toolbar::PlayerView {
                        volume: VOLUME.get(),
                        now: now.as_ref(),
                        seeking: SEEKING.get(),
                    };
                    toolbar::paint_pip_player(dc, area, view, dpi)
                });
                ZONES.set(zones);
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        // Alt+F4 closes the tab, as closing a window does (Ctrl+Shift+T reopens it).
        WM_CLOSE => {
            if let Some(id) = browser::pip_tab() {
                browser::run(Action::Close(id));
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
