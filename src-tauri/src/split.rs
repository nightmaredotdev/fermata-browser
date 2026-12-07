//! Two tabs sharing the page area: where each one goes, the line between them that
//! the mouse can move, and the preview shown while a tab is dragged onto a page.

use crate::{
    browser::{self, Action},
    state::{self, Split},
    toolbar, window,
};
use std::cell::Cell;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, FillRect, ScreenToClient,
    HDC, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The line between the two pages, in pixels at 100% scale.
const GAP: i32 = 6;
/// A page dragged smaller than this ends the split, in pixels at 100% scale.
const MIN_PANE: i32 = 120;

thread_local! {
    /// Whether the line between the pages is being dragged.
    static DRAGGING: Cell<bool> = const { Cell::new(false) };
    static PREVIEW: Cell<isize> = const { Cell::new(0) };
}

fn scaled(value: i32) -> i32 {
    let dpi = unsafe { GetDpiForWindow(window::hwnd()) }.max(96);
    value * dpi as i32 / 96
}

/// The page area: the window below the toolbar.
pub fn page_area() -> RECT {
    let mut rect = window::client_rect();
    rect.top = toolbar::height_px().min(rect.bottom);
    rect
}

/// The first tab's area, the line, and the second tab's area.
pub fn panes(area: RECT, split: &Split, gap: i32) -> [RECT; 3] {
    let (start, end) = if split.side_by_side {
        (area.left, area.right)
    } else {
        (area.top, area.bottom)
    };
    let room = (end - start - gap).max(0);
    let cut = start + (f64::from(room) * split.ratio.clamp(0.0, 1.0)).round() as i32;
    let part = |from: i32, to: i32| {
        if split.side_by_side {
            RECT {
                left: from,
                right: to,
                ..area
            }
        } else {
            RECT {
                top: from,
                bottom: to,
                ..area
            }
        }
    };
    [part(start, cut), part(cut, cut + gap), part(cut + gap, end)]
}

/// Where a tab of the split goes; `None` when the tab is not in it.
pub fn pane_of(id: u64, split: &Split) -> Option<RECT> {
    let [first, _, second] = panes(page_area(), split, scaled(GAP));
    if split.first == id {
        Some(first)
    } else if split.second == id {
        Some(second)
    } else {
        None
    }
}

fn shown_split() -> Option<Split> {
    state::with(|browser| browser.shown_split()).flatten()
}

fn inside(rect: &RECT, point: POINT) -> bool {
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
}

/// The line between the pages, a little wider so it is easy to grab.
fn divider() -> Option<(Split, RECT)> {
    let split = shown_split()?;
    let [_, mut line, _] = panes(page_area(), &split, scaled(GAP));
    let grab = scaled(2);
    if split.side_by_side {
        line.left -= grab;
        line.right += grab;
    } else {
        line.top -= grab;
        line.bottom += grab;
    }
    Some((split, line))
}

/// The resize cursor over the line between the pages.
pub fn cursor_at(point: POINT) -> bool {
    let Some((split, line)) = divider() else {
        return false;
    };
    if !inside(&line, point) && !DRAGGING.get() {
        return false;
    }
    let cursor = if split.side_by_side {
        IDC_SIZEWE
    } else {
        IDC_SIZENS
    };
    unsafe {
        if let Ok(cursor) = LoadCursorW(None, cursor) {
            SetCursor(Some(cursor));
        }
    }
    true
}

/// A press on the window itself: the line between the pages starts a drag, and an
/// empty page (which has no view to take the click) becomes the active one.
pub fn press(point: POINT) {
    if divider().is_some_and(|(_, line)| inside(&line, point)) {
        DRAGGING.set(true);
        unsafe {
            SetCapture(window::hwnd());
        }
        return;
    }
    let Some(split) = shown_split() else {
        return;
    };
    for id in [split.first, split.second] {
        if pane_of(id, &split).is_some_and(|pane| inside(&pane, point)) {
            browser::run(Action::Activate(id));
        }
    }
}

/// Moves the line between the pages with the mouse.
pub fn drag(point: POINT) {
    if !DRAGGING.get() {
        return;
    }
    let area = page_area();
    let gap = scaled(GAP);
    let changed = state::with(|browser| {
        let split = browser.split.as_mut()?;
        let (start, end, at) = if split.side_by_side {
            (area.left, area.right, point.x)
        } else {
            (area.top, area.bottom, point.y)
        };
        let room = f64::from((end - start - gap).max(1));
        split.ratio = (f64::from(at - start - gap / 2) / room).clamp(0.0, 1.0);
        Some(())
    })
    .flatten();
    if changed.is_some() {
        browser::resize_views();
        window::repaint();
    }
}

/// Ends a drag of the line. A page left too small closes the split, keeping the other.
pub fn release() {
    if !DRAGGING.replace(false) {
        return;
    }
    unsafe {
        let _ = ReleaseCapture();
    }
    let Some(split) = shown_split() else {
        return;
    };
    let [first, _, second] = panes(page_area(), &split, scaled(GAP));
    let size = |rect: RECT| {
        if split.side_by_side {
            rect.right - rect.left
        } else {
            rect.bottom - rect.top
        }
    };
    let min = scaled(MIN_PANE);
    if size(first) < min {
        browser::run(Action::Unsplit(Some(split.second)));
    } else if size(second) < min {
        browser::run(Action::Unsplit(Some(split.first)));
    }
}

/// Paints the line between the pages.
pub fn paint(dc: HDC) {
    let Some(split) = shown_split() else {
        return;
    };
    let [_, mut line, _] = panes(page_area(), &split, scaled(GAP));
    // A thin stroke in the middle of the gap, like the toolbar's bottom edge.
    let width = scaled(1).max(1);
    if split.side_by_side {
        line.left = (line.left + line.right - width) / 2;
        line.right = line.left + width;
    } else {
        line.top = (line.top + line.bottom - width) / 2;
        line.bottom = line.top + width;
    }
    unsafe {
        let brush = CreateSolidBrush(toolbar::line_color());
        FillRect(dc, &line, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// Where a tab dragged from the toolbar would go if dropped at a screen point.
pub struct Drop {
    pub target: u64,
    pub side_by_side: bool,
    /// The dragged tab goes right of or below the target.
    pub after: bool,
    preview: RECT,
}

/// The page under the point is split towards its nearest edge.
pub fn drop_at(dragged: u64, screen: POINT) -> Option<Drop> {
    let mut point = screen;
    unsafe {
        let _ = ScreenToClient(window::hwnd(), &mut point);
    }
    let area = page_area();
    if !inside(&area, point) {
        return None;
    }
    let (active, split) =
        state::with(|browser| Some((browser.active()?.id, browser.shown_split()))).flatten()?;
    let (target, pane) = match split {
        Some(split) => [split.first, split.second]
            .into_iter()
            .find_map(|id| Some((id, pane_of(id, &split).filter(|pane| inside(pane, point))?)))?,
        None => (active, area),
    };
    if target == dragged {
        return None;
    }
    let width = f64::from((pane.right - pane.left).max(1));
    let height = f64::from((pane.bottom - pane.top).max(1));
    let x = f64::from(point.x - pane.left) / width - 0.5;
    let y = f64::from(point.y - pane.top) / height - 0.5;
    let side_by_side = x.abs() >= y.abs();
    let after = if side_by_side { x >= 0.0 } else { y >= 0.0 };
    let mut preview = pane;
    match (side_by_side, after) {
        (true, true) => preview.left = (pane.left + pane.right) / 2,
        (true, false) => preview.right = (pane.left + pane.right) / 2,
        (false, true) => preview.top = (pane.top + pane.bottom) / 2,
        (false, false) => preview.bottom = (pane.top + pane.bottom) / 2,
    }
    Some(Drop {
        target,
        side_by_side,
        after,
        preview,
    })
}

/// Shows where a dragged tab would go, or hides the preview.
pub fn show_preview(drop: Option<&Drop>) {
    let Some(drop) = drop else {
        let hwnd = PREVIEW.get();
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
            }
        }
        return;
    };
    let Some(hwnd) = preview_window() else {
        return;
    };
    let rect = drop.preview;
    let mut corner = POINT {
        x: rect.left,
        y: rect.top,
    };
    unsafe {
        let _ = ClientToScreen(window::hwnd(), &mut corner);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            corner.x,
            corner.y,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// Drops a dragged tab: it is split with the page under the point.
pub fn drop_tab(dragged: u64, screen: POINT) {
    show_preview(None);
    if let Some(drop) = drop_at(dragged, screen) {
        browser::run(Action::SplitWith {
            target: drop.target,
            dragged,
            side_by_side: drop.side_by_side,
            after: drop.after,
        });
    }
}

/// A see-through window over the page; made on the first drag and kept hidden after.
fn preview_window() -> Option<HWND> {
    let existing = PREVIEW.get();
    if existing != 0 {
        return Some(HWND(existing as *mut _));
    }
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(preview_proc),
            hInstance: instance.into(),
            lpszClassName: w!("StillDropPreview"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("StillDropPreview"),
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
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 56, LWA_ALPHA);
        PREVIEW.set(hwnd.0 as isize);
        Some(hwnd)
    }
}

unsafe extern "system" fn preview_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let brush = CreateSolidBrush(toolbar::ink_color());
        FillRect(dc, &paint.rcPaint, brush);
        let _ = DeleteObject(brush.into());
        let _ = EndPaint(hwnd, &paint);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(side_by_side: bool, ratio: f64) -> Split {
        Split {
            first: 1,
            second: 2,
            side_by_side,
            ratio,
        }
    }

    #[test]
    fn panes_share_the_area_around_the_line() {
        let area = RECT {
            left: 0,
            top: 56,
            right: 1006,
            bottom: 756,
        };
        let [first, line, second] = panes(area, &split(true, 0.5), 6);
        assert_eq!((first.left, first.right), (0, 500));
        assert_eq!((line.left, line.right), (500, 506));
        assert_eq!((second.left, second.right), (506, 1006));
        assert_eq!((first.top, second.bottom), (56, 756));

        let [first, line, second] = panes(area, &split(false, 0.25), 6);
        assert_eq!((first.top, first.bottom), (56, 230));
        assert_eq!((line.top, line.bottom), (230, 236));
        assert_eq!((second.top, second.bottom), (236, 756));
        assert_eq!((first.left, second.right), (0, 1006));
    }

    #[test]
    fn partners_are_found_both_ways() {
        let split = split(true, 0.5);
        assert_eq!(split.partner(1), Some(2));
        assert_eq!(split.partner(2), Some(1));
        assert_eq!(split.partner(3), None);
        assert!(split.has(2) && !split.has(3));
    }
}
