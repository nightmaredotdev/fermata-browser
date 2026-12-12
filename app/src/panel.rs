//! A small list over the page, drawn like the tab strip: the tabs while `Ctrl+Tab` is
//! held, or the history, bookmarks or downloads searched from the address box (see
//! `lists`). It never takes the focus, so typing and the held keys stay where they were.

use crate::{browser, toolbar, window};
use std::cell::{Cell, RefCell};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One row's height, at 100% scale.
pub const ROW: i32 = 32;
/// The space around the rows, at 100% scale.
pub const PAD: i32 = 6;
/// The most rows shown at once; the list scrolls to keep the highlighted row in view.
pub const VISIBLE: usize = 10;
const WIDTH: i32 = 460;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Tabs,
    History,
    Bookmarks,
    Downloads,
    /// Pages suggested while an address is typed (see `lists::suggest`).
    Suggestions,
}

/// No row is marked (suggestions, until an arrow key marks one).
pub const NO_HIGHLIGHT: usize = usize::MAX;

pub struct Row {
    pub title: String,
    /// Shown muted at the end of the row: the site, or a download's progress.
    pub detail: String,
    /// A dot before the title, for tabs: `Some(true)` for a live page, `Some(false)`
    /// for a sleeping one.
    pub dot: Option<bool>,
}

struct Panel {
    kind: Kind,
    rows: Vec<Row>,
    highlight: usize,
    scroll: usize,
}

thread_local! {
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn hwnd() -> Option<HWND> {
    let hwnd = WINDOW.get();
    (hwnd != 0).then_some(HWND(hwnd as *mut _))
}

fn scaled(value: i32) -> i32 {
    value * unsafe { GetDpiForWindow(window::hwnd()) }.max(96) as i32 / 96
}

/// Shows the list (or replaces what it shows) with `highlight` marked.
pub fn show(kind: Kind, rows: Vec<Row>, highlight: usize) {
    let count = rows.len().clamp(1, VISIBLE) as i32;
    PANEL.with(|cell| {
        let scroll = cell.borrow().as_ref().map_or(0, |panel| panel.scroll);
        *cell.borrow_mut() = Some(Panel {
            kind,
            rows,
            highlight,
            scroll,
        });
    });
    keep_in_view();
    announce_highlight();
    let Some(hwnd) = hwnd().or_else(create) else {
        return;
    };
    let width = scaled(WIDTH);
    let height = count * scaled(ROW) + 2 * scaled(PAD);
    let (left, top) = match kind {
        // Under the address box, like a list of suggestions.
        Kind::History | Kind::Bookmarks | Kind::Downloads | Kind::Suggestions => {
            let pill = toolbar::address_screen_rect();
            (pill.left, pill.bottom + scaled(4))
        }
        // Centred over the page, just below the toolbar.
        Kind::Tabs => {
            let mut frame = RECT::default();
            unsafe {
                let _ = GetWindowRect(window::hwnd(), &mut frame);
            }
            (
                (frame.left + frame.right - width) / 2,
                frame.top + toolbar::height_px() + scaled(PAD * 2),
            )
        }
    };
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            left,
            top,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Marks another row.
pub fn set_highlight(highlight: usize) {
    PANEL.with(|cell| {
        if let Some(panel) = cell.borrow_mut().as_mut() {
            panel.highlight = highlight;
        }
    });
    keep_in_view();
    announce_highlight();
    if let Some(hwnd) = hwnd() {
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

/// The list never takes the focus (typing stays in the address box), so a screen
/// reader is told the marked row each time it changes.
fn announce_highlight() {
    thread_local! {
        static LAST: RefCell<String> = const { RefCell::new(String::new()) };
    }
    // Nothing to build without a screen reader.
    if !crate::uia::listening() {
        return;
    }
    let text = PANEL.with(|cell| {
        let cell = cell.borrow();
        let panel = cell.as_ref()?;
        let row = panel.rows.get(panel.highlight)?;
        Some(format!(
            "{}{}{}, {} of {}",
            row.title,
            if row.detail.is_empty() { "" } else { ", " },
            row.detail,
            panel.highlight + 1,
            panel.rows.len()
        ))
    });
    let Some(text) = text else {
        return;
    };
    if LAST.with(|last| last.replace(text.clone())) != text {
        crate::uia::announce(window::hwnd(), &text);
    }
}

fn keep_in_view() {
    PANEL.with(|cell| {
        if let Some(panel) = cell
            .borrow_mut()
            .as_mut()
            .filter(|panel| panel.highlight != NO_HIGHLIGHT)
        {
            if panel.highlight < panel.scroll {
                panel.scroll = panel.highlight;
            } else if panel.highlight >= panel.scroll + VISIBLE {
                panel.scroll = panel.highlight + 1 - VISIBLE;
            }
            panel.scroll = panel.scroll.min(panel.rows.len().saturating_sub(VISIBLE));
        }
    });
}

/// Keeps the list out of captures whenever the main window is.
pub fn match_capture() {
    if let Some(hwnd) = hwnd() {
        window::copy_capture(hwnd);
    }
}

/// Hides the list if it shows `kind`.
pub fn hide(kind: Kind) {
    let shown = PANEL.with(|cell| {
        let mut cell = cell.borrow_mut();
        let shown = cell.as_ref().is_some_and(|panel| panel.kind == kind);
        if shown {
            *cell = None;
        }
        shown
    });
    if let (true, Some(hwnd)) = (shown, hwnd()) {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn create() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("FermataPanel"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("FermataPanel"),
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
        WINDOW.set(hwnd.0 as isize);
        window::copy_capture(hwnd);
        Some(hwnd)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let y = ((lparam.0 >> 16) & 0xffff) as u16 as i16 as i32;
            let clicked = PANEL.with(|cell| {
                let cell = cell.borrow();
                let panel = cell.as_ref()?;
                let row = panel.scroll + ((y - scaled(PAD)).max(0) / scaled(ROW)) as usize;
                (row < panel.rows.len()).then_some((panel.kind, row))
            });
            if let Some((kind, row)) = clicked {
                browser::panel_clicked(kind, row, message == WM_RBUTTONDOWN);
            }
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            PANEL.with(|cell| {
                if let Some(panel) = cell.borrow().as_ref() {
                    let end = (panel.scroll + VISIBLE).min(panel.rows.len());
                    let empty = match panel.kind {
                        Kind::Tabs | Kind::Suggestions => "",
                        Kind::History => "No pages match",
                        Kind::Bookmarks => "No bookmarks match",
                        Kind::Downloads => "No downloads in this session",
                    };
                    toolbar::paint_panel(
                        dc,
                        rect,
                        &panel.rows[panel.scroll..end],
                        panel.highlight.checked_sub(panel.scroll),
                        empty,
                        GetDpiForWindow(hwnd).max(96),
                    );
                }
            });
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
