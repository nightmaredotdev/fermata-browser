//! Link previews: `Shift+click` on a link opens it in a panel over the page, with the
//! page dimmed behind it, without adding a tab. `Escape`, a click on the dimmed page
//! or a middle-click on the panel's strip closes it; double-clicking the strip keeps
//! the page as a tab. Only one preview is open at a time.
//!
//! Two windows, both owned by the main window so they move and minimize with it: a
//! see-through dark backdrop over the page area, and the panel above it holding the
//! page's view under a strip like the active tab's. A previewed page going full screen
//! stays a preview: the panel covers the whole window, without its strip, until it
//! leaves full screen.

use crate::{
    browser::{self, Action},
    split, toolbar, window,
};
use std::cell::Cell;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
    PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The strip along the top of the panel, at 100% scale.
const STRIP: i32 = 28;
/// The dark edge around the page inside the panel.
const EDGE: i32 = 1;
/// How dark the page behind gets (0 to 255).
const DIM: u8 = 150;

thread_local! {
    static BACKDROP: Cell<isize> = const { Cell::new(0) };
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    /// The previewed page is full screen.
    static FULL: Cell<bool> = const { Cell::new(false) };
}

/// The previewed page entered or left full screen.
pub fn set_full(on: bool) {
    FULL.set(on);
    place();
    repaint();
}

fn handle(cell: &'static std::thread::LocalKey<Cell<isize>>) -> Option<HWND> {
    let hwnd = cell.get();
    (hwnd != 0).then_some(HWND(hwnd as *mut _))
}

pub fn hwnd() -> Option<HWND> {
    handle(&WINDOW)
}

fn scaled(value: i32) -> i32 {
    value * unsafe { GetDpiForWindow(window::hwnd()) }.max(96) as i32 / 96
}

/// The panel, opened over the page if it is not open yet.
pub fn open() -> Option<HWND> {
    if let Some(hwnd) = hwnd() {
        return Some(hwnd);
    }
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        for (name, proc, style) in [
            (
                w!("FermataGlanceBackdrop"),
                backdrop_proc as WindowProc,
                CS_HREDRAW,
            ),
            (w!("FermataGlance"), window_proc as WindowProc, CS_DBLCLKS),
        ] {
            let class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style,
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: name,
                ..Default::default()
            };
            // Fails harmlessly once the class is registered.
            RegisterClassExW(&class);
        }
        let backdrop = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("FermataGlanceBackdrop"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            Some(window::hwnd()),
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(backdrop, COLORREF(0), DIM, LWA_ALPHA);
        // Owned by the backdrop, so it always sits above it.
        let Ok(panel) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("FermataGlance"),
            w!("Fermata"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            Some(backdrop),
            None,
            Some(instance.into()),
            None,
        ) else {
            let _ = DestroyWindow(backdrop);
            return None;
        };
        BACKDROP.set(backdrop.0 as isize);
        WINDOW.set(panel.0 as isize);
        match_capture();
        place();
        let _ = ShowWindow(backdrop, SW_SHOWNOACTIVATE);
        let _ = ShowWindow(panel, SW_SHOW);
        Some(panel)
    }
}

type WindowProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Closes both windows. The tab itself is closed or kept by `browser`.
pub fn close() {
    let (panel, backdrop) = (hwnd(), handle(&BACKDROP));
    FULL.set(false);
    WINDOW.set(0);
    BACKDROP.set(0);
    unsafe {
        if let Some(panel) = panel {
            let _ = DestroyWindow(panel);
        }
        if let Some(backdrop) = backdrop {
            let _ = DestroyWindow(backdrop);
        }
    }
}

/// Fits both windows to the page area of the main window, after it moved or resized.
pub fn place() {
    let (Some(panel), Some(backdrop)) = (hwnd(), handle(&BACKDROP)) else {
        return;
    };
    let full = FULL.get();
    let area = if full {
        window::client_rect()
    } else {
        split::page_area()
    };
    let mut origin = POINT {
        x: area.left,
        y: area.top,
    };
    unsafe {
        let _ = ClientToScreen(window::hwnd(), &mut origin);
    }
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let (side, above) = if full {
        (0, 0)
    } else {
        (
            (width * 6 / 100).max(scaled(16)),
            (height * 4 / 100).max(scaled(12)),
        )
    };
    let flags = SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe {
        let _ = SetWindowPos(backdrop, None, origin.x, origin.y, width, height, flags);
        let _ = SetWindowPos(
            panel,
            None,
            origin.x + side,
            origin.y + above,
            (width - 2 * side).max(1),
            (height - 2 * above).max(1),
            flags,
        );
    }
}

/// Where the page goes inside the panel: below the strip, inside the edge.
pub fn page_rect() -> RECT {
    let Some(hwnd) = hwnd() else {
        return RECT::default();
    };
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rect);
    }
    if FULL.get() {
        return rect;
    }
    RECT {
        left: rect.left + scaled(EDGE),
        top: rect.top + scaled(STRIP),
        right: rect.right - scaled(EDGE),
        bottom: rect.bottom - scaled(EDGE),
    }
}

/// Redraws the strip after the page's title or loading changed.
pub fn repaint() {
    if let Some(hwnd) = hwnd() {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// Hidden from screenshots and screen sharing along with the main window.
pub fn match_capture() {
    unsafe {
        let mut affinity = 0;
        if GetWindowDisplayAffinity(window::hwnd(), &mut affinity).is_err() {
            return;
        }
        for hwnd in [hwnd(), handle(&BACKDROP)].into_iter().flatten() {
            let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(affinity));
        }
    }
}

unsafe extern "system" fn backdrop_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // A click on the dimmed page closes the preview.
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
            browser::run(Action::CloseGlance);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let brush = CreateSolidBrush(COLORREF(0));
            FillRect(dc, &paint.rcPaint, brush);
            let _ = DeleteObject(brush.into());
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let in_strip =
        || !FULL.get() && ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32 <= scaled(STRIP);
    match message {
        WM_LBUTTONDBLCLK if in_strip() => {
            if let Some(id) = browser::glance_tab() {
                browser::run(Action::Activate(id));
            }
            return LRESULT(0);
        }
        WM_MBUTTONUP if in_strip() => {
            browser::run(Action::CloseGlance);
            return LRESULT(0);
        }
        WM_KEYDOWN if wparam.0 == 0x1B => {
            browser::run(Action::CloseGlance);
            return LRESULT(0);
        }
        // Alt+F4 closes the preview, not Fermata.
        WM_CLOSE => {
            browser::run(Action::CloseGlance);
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
            strip.bottom = scaled(STRIP);
            if let Some(id) = browser::glance_tab() {
                let dpi = GetDpiForWindow(hwnd).max(96);
                toolbar::paint_tab_strip(dc, strip, id, None, dpi, false);
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
