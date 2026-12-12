//! Up to four tabs sharing the page area: where each one goes, the lines between them
//! that the mouse can move, and the preview shown while a tab is dragged onto a page.

use crate::{
    browser::{self, Action},
    state, toolbar, window,
};
use std::cell::{Cell, RefCell};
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

/// The most pages on screen at once.
pub const MAX_PAGES: usize = 4;
/// The line between two pages, in pixels at 100% scale.
const GAP: i32 = 6;
/// A page is only split while both halves would get at least this, at 100% scale.
const MIN_SPLIT: i32 = 300;
/// A side dragged smaller than this closes, in pixels at 100% scale.
const MIN_PANE: i32 = 120;
/// The frame around each page of a split, drawn only around the focused one, at 100%
/// scale. Every page keeps it, so moving the focus never resizes a page.
const BORDER: i32 = 2;
/// Dropping a tab this close to the page area's outer edge puts it along the whole
/// edge, at 100% scale.
const EDGE_BAND: i32 = 28;
/// Dropping a tab this close to a line between pages puts it there, the row or column
/// evened out, at 100% scale.
const LINE_BAND: i32 = 12;
/// Holds a moving tab's new place while it leaves its old one.
const PLACEHOLDER: u64 = u64::MAX;

thread_local! {
    /// The line being dragged, as the path to its split (see `Pane::node_mut`).
    static DRAGGING: RefCell<Option<Vec<bool>>> = const { RefCell::new(None) };
    static PREVIEW: Cell<isize> = const { Cell::new(0) };
}

/// The page area's layout: a tab, or an area cut in two, each side laid out again.
#[derive(Debug, Clone, PartialEq)]
pub enum Pane {
    Tab(u64),
    Split {
        side_by_side: bool,
        /// The first side's share of the space, between 0 and 1.
        ratio: f64,
        /// The left or top side.
        first: Box<Pane>,
        /// The right or bottom side.
        second: Box<Pane>,
    },
}

/// A line between two sides: the path to its split, the line itself, and the area the
/// split divides.
pub struct Line {
    pub path: Vec<bool>,
    pub rect: RECT,
    pub area: RECT,
    pub side_by_side: bool,
}

impl Pane {
    /// The tabs in the layout, left to right and top to bottom.
    pub fn tabs(&self) -> Vec<u64> {
        let mut tabs = Vec::new();
        self.collect(&mut tabs);
        tabs
    }

    fn collect(&self, tabs: &mut Vec<u64>) {
        match self {
            Pane::Tab(id) => tabs.push(*id),
            Pane::Split { first, second, .. } => {
                first.collect(tabs);
                second.collect(tabs);
            }
        }
    }

    pub fn has(&self, id: u64) -> bool {
        match self {
            Pane::Tab(tab) => *tab == id,
            Pane::Split { first, second, .. } => first.has(id) || second.has(id),
        }
    }

    pub fn first_tab(&self) -> u64 {
        match self {
            Pane::Tab(id) => *id,
            Pane::Split { first, .. } => first.first_tab(),
        }
    }

    /// Cuts `target`'s side in two, with `new` right of or below it when `after`.
    pub fn split(&mut self, target: u64, new: u64, side_by_side: bool, after: bool) -> bool {
        match self {
            Pane::Tab(id) if *id == target => {
                let (first, second) = if after { (target, new) } else { (new, target) };
                *self = Pane::Split {
                    side_by_side,
                    ratio: 0.5,
                    first: Box::new(Pane::Tab(first)),
                    second: Box::new(Pane::Tab(second)),
                };
                true
            }
            Pane::Tab(_) => false,
            Pane::Split { first, second, .. } => {
                first.split(target, new, side_by_side, after)
                    || second.split(target, new, side_by_side, after)
            }
        }
    }

    /// Puts `new` beside `target` that way (`after`: right or below), every page of that
    /// row or column getting the same share. `target` not yet in such a row is cut in
    /// half, which is the same thing for two pages.
    pub fn insert_even(&mut self, target: u64, new: u64, side_by_side: bool, after: bool) -> bool {
        let row = matches!(self, Pane::Split { side_by_side: way, .. } if *way == side_by_side)
            && self.row_holds(side_by_side, target);
        if row {
            let mut members = Vec::new();
            self.row_members(side_by_side, &[], &[], &mut members, &mut None);
            let Some(at) = members
                .iter()
                .position(|member| *member == Pane::Tab(target))
            else {
                return false;
            };
            members.insert(if after { at + 1 } else { at }, Pane::Tab(new));
            *self = even_row(members, side_by_side);
            return true;
        }
        match self {
            Pane::Tab(id) if *id == target => self.split(target, new, side_by_side, after),
            Pane::Tab(_) => false,
            Pane::Split { first, second, .. } => {
                first.insert_even(target, new, side_by_side, after)
                    || second.insert_even(target, new, side_by_side, after)
            }
        }
    }

    /// Puts `new` where the line at `path` is, every page of that line's row or column
    /// getting the same share.
    pub fn insert_at_line(&mut self, path: &[bool], new: u64) -> bool {
        let Some(Pane::Split { side_by_side, .. }) = self.node(path) else {
            return false;
        };
        let way = *side_by_side;
        // The row starts at the highest split above the line that runs the same way.
        let mut top = path.len();
        while top > 0
            && matches!(self.node(&path[..top - 1]), Some(Pane::Split { side_by_side, .. }) if *side_by_side == way)
        {
            top -= 1;
        }
        let Some(row) = self.node_mut(&path[..top]) else {
            return false;
        };
        let mut members = Vec::new();
        let mut at = None;
        row.row_members(way, &path[..top], path, &mut members, &mut at);
        let Some(at) = at else {
            return false;
        };
        members.insert(at, Pane::Tab(new));
        *row = even_row(members, way);
        true
    }

    /// Whether `id` is one of the pages of this row itself (not inside a part of it
    /// cut the other way).
    fn row_holds(&self, side_by_side: bool, id: u64) -> bool {
        match self {
            Pane::Tab(tab) => *tab == id,
            Pane::Split {
                side_by_side: way,
                first,
                second,
                ..
            } if *way == side_by_side => {
                first.row_holds(side_by_side, id) || second.row_holds(side_by_side, id)
            }
            Pane::Split { .. } => false,
        }
    }

    /// The parts of this row in order; `at` is set to how many come before the line
    /// at `line` (paths are from the top of the layout, `path` being this node's).
    fn row_members(
        &self,
        side_by_side: bool,
        path: &[bool],
        line: &[bool],
        members: &mut Vec<Pane>,
        at: &mut Option<usize>,
    ) {
        match self {
            Pane::Split {
                side_by_side: way,
                first,
                second,
                ..
            } if *way == side_by_side => {
                let mut down = path.to_vec();
                down.push(false);
                first.row_members(side_by_side, &down, line, members, at);
                if path == line {
                    *at = Some(members.len());
                }
                *down.last_mut().unwrap() = true;
                second.row_members(side_by_side, &down, line, members, at);
            }
            _ => members.push(self.clone()),
        }
    }

    /// The node at a path of sides from the top (`true` for the second side).
    fn node(&self, path: &[bool]) -> Option<&Pane> {
        let Some((&second_side, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Pane::Split { first, second, .. } => {
                if second_side {
                    second.node(rest)
                } else {
                    first.node(rest)
                }
            }
            Pane::Tab(_) => None,
        }
    }

    /// The layout without a tab. The other pages of its row (or column) share its space
    /// in proportion to their sizes: from three equal pages, two halves are left.
    pub fn without(mut self, id: u64) -> Option<Pane> {
        if self == Pane::Tab(id) {
            return None;
        }
        self.leave_row(id);
        Some(self)
    }

    fn leave_row(&mut self, id: u64) -> bool {
        let Pane::Split { side_by_side, .. } = self else {
            return false;
        };
        let way = *side_by_side;
        // The first split down from the top whose row holds the tab is that row's top.
        if self.row_holds(way, id) {
            let mut members = Vec::new();
            self.row_shares(way, 1.0, &mut members);
            members.retain(|(member, _)| *member != Pane::Tab(id));
            *self = shared_row(members, way);
            return true;
        }
        let Pane::Split { first, second, .. } = self else {
            return false;
        };
        first.leave_row(id) || second.leave_row(id)
    }

    /// The parts of this row in order, with each one's share of it.
    fn row_shares(&self, side_by_side: bool, share: f64, out: &mut Vec<(Pane, f64)>) {
        match self {
            Pane::Split {
                side_by_side: way,
                ratio,
                first,
                second,
            } if *way == side_by_side => {
                first.row_shares(side_by_side, share * ratio, out);
                second.row_shares(side_by_side, share * (1.0 - ratio), out);
            }
            _ => out.push((self.clone(), share)),
        }
    }

    /// The layout with `new` along a whole edge (`after`: right or bottom). When the
    /// layout is already a row that way, `new` joins it and every page of it gets the
    /// same share; otherwise it takes half.
    pub fn with_edge(self, new: u64, side_by_side: bool, after: bool) -> Pane {
        let mut members = Vec::new();
        self.row_members(side_by_side, &[], &[], &mut members, &mut None);
        let at = if after { members.len() } else { 0 };
        members.insert(at, Pane::Tab(new));
        even_row(members, side_by_side)
    }

    /// Swaps the two sides of the split `id` sits directly in; the sizes stay.
    pub fn swap_beside(&mut self, id: u64) -> bool {
        let Pane::Split { first, second, .. } = self else {
            return false;
        };
        if **first == Pane::Tab(id) || **second == Pane::Tab(id) {
            std::mem::swap(first, second);
            true
        } else {
            first.swap_beside(id) || second.swap_beside(id)
        }
    }

    /// Turns the split `id` sits directly in: side by side becomes one above the other,
    /// and back.
    pub fn turn_beside(&mut self, id: u64) -> bool {
        let Pane::Split {
            side_by_side,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        if **first == Pane::Tab(id) || **second == Pane::Tab(id) {
            *side_by_side = !*side_by_side;
            true
        } else {
            first.turn_beside(id) || second.turn_beside(id)
        }
    }

    /// Trades the places of two tabs; if `b` is not in the layout, it takes `a`'s place.
    pub fn exchange(&mut self, a: u64, b: u64) {
        match self {
            Pane::Tab(id) if *id == a => *id = b,
            Pane::Tab(id) if *id == b => *id = a,
            Pane::Tab(_) => {}
            Pane::Split { first, second, .. } => {
                first.exchange(a, b);
                second.exchange(a, b);
            }
        }
    }

    /// The tab that takes over a tab's space when it leaves.
    pub fn sibling_of(&self, id: u64) -> Option<u64> {
        let Pane::Split { first, second, .. } = self else {
            return None;
        };
        if **first == Pane::Tab(id) {
            Some(second.first_tab())
        } else if **second == Pane::Tab(id) {
            Some(first.first_tab())
        } else {
            first.sibling_of(id).or_else(|| second.sibling_of(id))
        }
    }

    /// The split at a path of sides from the top (`true` for the second side).
    pub fn node_mut(&mut self, path: &[bool]) -> Option<&mut Pane> {
        let Some((&second_side, rest)) = path.split_first() else {
            return Some(self);
        };
        match self {
            Pane::Split { first, second, .. } => {
                if second_side {
                    second.node_mut(rest)
                } else {
                    first.node_mut(rest)
                }
            }
            Pane::Tab(_) => None,
        }
    }

    /// Where each tab goes in `area`.
    pub fn rects(&self, area: RECT, gap: i32, out: &mut Vec<(u64, RECT)>) {
        match self {
            Pane::Tab(id) => out.push((*id, area)),
            Pane::Split {
                side_by_side,
                ratio,
                first,
                second,
            } => {
                let [a, _, b] = halves(area, *side_by_side, *ratio, gap);
                first.rects(a, gap, out);
                second.rects(b, gap, out);
            }
        }
    }

    /// Every line between sides in `area`.
    pub fn lines(&self, area: RECT, gap: i32, path: &mut Vec<bool>, out: &mut Vec<Line>) {
        if let Pane::Split {
            side_by_side,
            ratio,
            first,
            second,
        } = self
        {
            let [a, line, b] = halves(area, *side_by_side, *ratio, gap);
            out.push(Line {
                path: path.clone(),
                rect: line,
                area,
                side_by_side: *side_by_side,
            });
            path.push(false);
            first.lines(a, gap, path, out);
            path.pop();
            path.push(true);
            second.lines(b, gap, path, out);
            path.pop();
        }
    }
}

/// Parts in a row (or column) of equal shares.
fn even_row(members: Vec<Pane>, side_by_side: bool) -> Pane {
    shared_row(
        members.into_iter().map(|member| (member, 1.0)).collect(),
        side_by_side,
    )
}

/// Parts in a row (or column) with the given shares, scaled to fill it.
fn shared_row(mut members: Vec<(Pane, f64)>, side_by_side: bool) -> Pane {
    let total: f64 = members.iter().map(|(_, share)| share).sum();
    let (first, share) = members.remove(0);
    if members.is_empty() {
        return first;
    }
    Pane::Split {
        side_by_side,
        ratio: if total > 0.0 { share / total } else { 0.5 },
        first: Box::new(first),
        second: Box::new(shared_row(members, side_by_side)),
    }
}

/// The first side, the line, and the second side of an area cut in two.
pub fn halves(area: RECT, side_by_side: bool, ratio: f64, gap: i32) -> [RECT; 3] {
    let (start, end) = if side_by_side {
        (area.left, area.right)
    } else {
        (area.top, area.bottom)
    };
    let room = (end - start - gap).max(0);
    let cut = start + (f64::from(room) * ratio.clamp(0.0, 1.0)).round() as i32;
    let part = |from: i32, to: i32| {
        if side_by_side {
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

fn length(rect: &RECT, side_by_side: bool) -> i32 {
    if side_by_side {
        rect.right - rect.left
    } else {
        rect.bottom - rect.top
    }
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

fn all_rects(layout: &Pane) -> Vec<(u64, RECT)> {
    let mut rects = Vec::new();
    layout.rects(page_area(), scaled(GAP), &mut rects);
    rects
}

/// Where a tab of the layout goes, inside its frame; `None` when the tab is not in it.
pub fn pane_of(id: u64, layout: &Pane) -> Option<RECT> {
    let border = scaled(BORDER);
    all_rects(layout)
        .into_iter()
        .find_map(|(tab, rect)| (tab == id).then_some(rect))
        .map(|rect| RECT {
            left: rect.left + border,
            top: rect.top + border,
            right: rect.right - border,
            bottom: rect.bottom - border,
        })
}

/// Whether `target`'s side is big enough to cut in two that way.
pub fn has_room(layout: &Pane, target: u64, side_by_side: bool) -> bool {
    pane_of(target, layout)
        .is_some_and(|rect| (length(&rect, side_by_side) - scaled(GAP)) / 2 >= scaled(MIN_SPLIT))
}

/// Whether a changed layout still gives every page it made smaller (and any new one)
/// at least the minimum that way.
pub fn fits(old: &Pane, new: &Pane, side_by_side: bool) -> bool {
    let before = all_rects(old);
    all_rects(new).into_iter().all(|(id, rect)| {
        let now = length(&rect, side_by_side);
        let was = before
            .iter()
            .find_map(|(tab, rect)| (*tab == id).then(|| length(rect, side_by_side)));
        was.is_some_and(|was| now >= was) || now >= scaled(MIN_SPLIT)
    })
}

fn shown_split() -> Option<Pane> {
    state::with(|browser| browser.shown_split().cloned()).flatten()
}

fn inside(rect: &RECT, point: POINT) -> bool {
    point.x >= rect.left && point.x < rect.right && point.y >= rect.top && point.y < rect.bottom
}

fn all_lines(layout: &Pane) -> Vec<Line> {
    let mut lines = Vec::new();
    layout.lines(page_area(), scaled(GAP), &mut Vec::new(), &mut lines);
    lines
}

/// The line under a point, a little wider than drawn so it is easy to grab.
fn line_at(point: POINT) -> Option<Line> {
    let grab = scaled(2);
    all_lines(&shown_split()?).into_iter().find(|line| {
        let mut rect = line.rect;
        if line.side_by_side {
            rect.left -= grab;
            rect.right += grab;
        } else {
            rect.top -= grab;
            rect.bottom += grab;
        }
        inside(&rect, point)
    })
}

/// The line being dragged, found again by its path.
fn dragged_line() -> Option<Line> {
    let path = DRAGGING.with(|dragging| dragging.borrow().clone())?;
    all_lines(&shown_split()?)
        .into_iter()
        .find(|line| line.path == path)
}

/// The resize cursor over a line between pages.
pub fn cursor_at(point: POINT) -> bool {
    let Some(line) = dragged_line().or_else(|| line_at(point)) else {
        return false;
    };
    let cursor = if line.side_by_side {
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

/// A press on the window itself: a line between pages starts a drag, and an empty page
/// (which has no view to take the click) becomes the active one.
pub fn press(point: POINT) {
    if let Some(line) = line_at(point) {
        DRAGGING.with(|dragging| *dragging.borrow_mut() = Some(line.path));
        unsafe {
            SetCapture(window::hwnd());
        }
        return;
    }
    let Some(layout) = shown_split() else {
        return;
    };
    if let Some((id, _)) = all_rects(&layout)
        .into_iter()
        .find(|(_, rect)| inside(rect, point))
    {
        browser::run(Action::Activate(id));
    }
}

/// Moves the dragged line with the mouse.
pub fn drag(point: POINT) {
    let Some(line) = dragged_line() else {
        return;
    };
    let gap = scaled(GAP);
    let (start, end, at) = if line.side_by_side {
        (line.area.left, line.area.right, point.x)
    } else {
        (line.area.top, line.area.bottom, point.y)
    };
    let room = f64::from((end - start - gap).max(1));
    let value = (f64::from(at - start - gap / 2) / room).clamp(0.0, 1.0);
    let changed = state::with(|browser| {
        if let Some(Pane::Split { ratio, .. }) = browser.split.as_mut()?.node_mut(&line.path) {
            *ratio = value;
        }
        Some(())
    })
    .flatten();
    if changed.is_some() {
        browser::resize_views();
        window::repaint();
    }
}

/// Ends a drag of a line. A side left too small closes, along with any pages in it.
pub fn release() {
    let Some(line) = dragged_line() else {
        DRAGGING.with(|dragging| dragging.borrow_mut().take());
        return;
    };
    DRAGGING.with(|dragging| dragging.borrow_mut().take());
    unsafe {
        let _ = ReleaseCapture();
    }
    let Some(Pane::Split { ratio, .. }) =
        shown_split().and_then(|mut layout| layout.node_mut(&line.path).cloned())
    else {
        return;
    };
    let [first, _, second] = halves(line.area, line.side_by_side, ratio, scaled(GAP));
    let min = scaled(MIN_PANE);
    if length(&first, line.side_by_side) < min {
        browser::run(Action::CloseSide {
            path: line.path,
            keep_first: false,
        });
    } else if length(&second, line.side_by_side) < min {
        browser::run(Action::CloseSide {
            path: line.path,
            keep_first: true,
        });
    }
}

/// Paints the lines between pages.
pub fn paint(dc: HDC) {
    let Some(layout) = shown_split() else {
        return;
    };
    let width = scaled(1).max(1);
    unsafe {
        let brush = CreateSolidBrush(toolbar::line_color());
        for line in all_lines(&layout) {
            // A thin stroke in the middle of the gap, like the toolbar's bottom edge.
            let mut rect = line.rect;
            if line.side_by_side {
                rect.left = (rect.left + rect.right - width) / 2;
                rect.right = rect.left + width;
            } else {
                rect.top = (rect.top + rect.bottom - width) / 2;
                rect.bottom = rect.top + width;
            }
            FillRect(dc, &rect, brush);
        }
        let _ = DeleteObject(brush.into());
    }
    // A light frame around the focused page.
    let active = state::with(|browser| browser.active().map(|tab| tab.id)).flatten();
    let Some((_, rect)) = all_rects(&layout)
        .into_iter()
        .find(|(id, _)| Some(*id) == active)
    else {
        return;
    };
    let border = scaled(BORDER);
    let edges = [
        RECT {
            bottom: rect.top + border,
            ..rect
        },
        RECT {
            top: rect.bottom - border,
            ..rect
        },
        RECT {
            right: rect.left + border,
            ..rect
        },
        RECT {
            left: rect.right - border,
            ..rect
        },
    ];
    unsafe {
        let brush = CreateSolidBrush(toolbar::focus_color());
        for edge in &edges {
            FillRect(dc, edge, brush);
        }
        let _ = DeleteObject(brush.into());
    }
}

/// Where a tab dragged from the toolbar would go if dropped at a screen point.
pub struct Drop {
    pub target: u64,
    pub side_by_side: bool,
    /// The dragged tab goes right of or below the target.
    pub after: bool,
    /// Dropped in the middle of a page: the two trade places.
    pub swap: bool,
    /// Dropped on the line between pages, or along the page area's outer edge: the
    /// layout it makes (that row or column shared equally).
    pub layout: Option<Pane>,
    preview: RECT,
}

/// The page under the point is split towards its nearest edge, if there is room and
/// fewer than four pages would be on screen. In the middle of a page of a split, the
/// dragged tab takes its place instead (trading places if it is on screen too).
pub fn drop_at(dragged: u64, screen: POINT) -> Option<Drop> {
    let mut point = screen;
    unsafe {
        let _ = ScreenToClient(window::hwnd(), &mut point);
    }
    let area = page_area();
    if !inside(&area, point) {
        return None;
    }
    let active = state::with(|browser| browser.active().map(|tab| tab.id)).flatten()?;
    let layout = shown_split().unwrap_or(Pane::Tab(active));
    // On an outer edge or a line, nothing else happens even when that drop cannot.
    if let Some(drop) = edge_drop(&layout, dragged, area, point) {
        return drop;
    }
    if let Some(drop) = line_drop(&layout, dragged, point) {
        return drop;
    }
    let (target, pane) = all_rects(&layout)
        .into_iter()
        .find(|(_, rect)| inside(rect, point))?;
    if target == dragged {
        return None;
    }
    let width = f64::from((pane.right - pane.left).max(1));
    let height = f64::from((pane.bottom - pane.top).max(1));
    let x = f64::from(point.x - pane.left) / width - 0.5;
    let y = f64::from(point.y - pane.top) / height - 0.5;
    let side_by_side = x.abs() >= y.abs();
    let after = if side_by_side { x >= 0.0 } else { y >= 0.0 };
    if x.abs() < 0.2 && y.abs() < 0.2 && matches!(layout, Pane::Split { .. }) {
        return Some(Drop {
            target,
            side_by_side,
            after,
            swap: true,
            layout: None,
            preview: pane,
        });
    }
    // A tab already on screen moves; its old place is closed first.
    let rest = if layout.has(dragged) {
        layout.without(dragged)?
    } else {
        layout
    };
    if rest.tabs().len() >= MAX_PAGES || !has_room(&rest, target, side_by_side) {
        return None;
    }
    let pane = pane_of(target, &rest)?;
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
        swap: false,
        layout: None,
        preview,
    })
}

/// A drop on (or right beside) the line between two pages: the tab goes in there, and
/// that row or column is evened out. A tab already on screen moves there. `None` when
/// the point is not on a line.
fn line_drop(layout: &Pane, dragged: u64, point: POINT) -> Option<Option<Drop>> {
    let band = scaled(LINE_BAND);
    let line = all_lines(layout).into_iter().find(|line| {
        let mut rect = line.rect;
        if line.side_by_side {
            rect.left -= band;
            rect.right += band;
        } else {
            rect.top -= band;
            rect.bottom += band;
        }
        inside(&rect, point)
    })?;
    Some(line_layout(layout, dragged, line))
}

fn line_layout(layout: &Pane, dragged: u64, line: Line) -> Option<Drop> {
    let on_screen = layout.has(dragged);
    if layout.tabs().len() - usize::from(on_screen) >= MAX_PAGES {
        return None;
    }
    // Put in first (the line's path is the layout's on screen), then leave the old place.
    let mut next = layout.clone();
    let mark = if on_screen { PLACEHOLDER } else { dragged };
    if !next.insert_at_line(&line.path, mark) {
        return None;
    }
    if on_screen {
        next = next.without(dragged)?;
        next.exchange(PLACEHOLDER, dragged);
    }
    if next == *layout || !fits(layout, &next, line.side_by_side) {
        return None;
    }
    let preview = pane_of(dragged, &next)?;
    Some(Drop {
        target: dragged,
        side_by_side: line.side_by_side,
        after: true,
        swap: false,
        layout: Some(next),
        preview,
    })
}

/// A drop in the band along the page area's outer edge of a split: the tab goes along
/// that whole edge, beside every page (see `Pane::with_edge`). `None` when the point is
/// not in that band.
fn edge_drop(layout: &Pane, dragged: u64, area: RECT, point: POINT) -> Option<Option<Drop>> {
    if !matches!(layout, Pane::Split { .. }) {
        return None;
    }
    let band = scaled(EDGE_BAND);
    let distances = [
        (point.x - area.left, true, false),
        (area.right - 1 - point.x, true, true),
        (point.y - area.top, false, false),
        (area.bottom - 1 - point.y, false, true),
    ];
    let (distance, side_by_side, after) = distances.into_iter().min_by_key(|(d, _, _)| *d)?;
    if distance >= band {
        return None;
    }
    Some(edge_layout(layout, dragged, side_by_side, after))
}

fn edge_layout(layout: &Pane, dragged: u64, side_by_side: bool, after: bool) -> Option<Drop> {
    let rest = if layout.has(dragged) {
        layout.clone().without(dragged)?
    } else {
        layout.clone()
    };
    if rest.tabs().len() >= MAX_PAGES {
        return None;
    }
    let next = rest.with_edge(dragged, side_by_side, after);
    if next == *layout || !fits(layout, &next, side_by_side) {
        return None;
    }
    let preview = pane_of(dragged, &next)?;
    Some(Drop {
        target: dragged,
        side_by_side,
        after,
        swap: false,
        layout: Some(next),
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
        // Left out of screenshots and screen sharing whenever the main window is.
        let mut affinity = 0;
        if GetWindowDisplayAffinity(window::hwnd(), &mut affinity).is_ok() {
            let _ = SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY(affinity));
        }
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
    match drop_at(dragged, screen) {
        Some(drop) if drop.swap => browser::run(Action::SwapWith {
            target: drop.target,
            dragged,
        }),
        Some(Drop {
            layout: Some(layout),
            ..
        }) => browser::show_layout(layout, dragged),
        Some(drop) => browser::run(Action::SplitWith {
            target: drop.target,
            dragged,
            side_by_side: drop.side_by_side,
            after: drop.after,
        }),
        None => {}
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
            lpszClassName: w!("FermataDropPreview"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("FermataDropPreview"),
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
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 110, LWA_ALPHA);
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
        let brush = CreateSolidBrush(toolbar::preview_color());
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

    const AREA: RECT = RECT {
        left: 0,
        top: 56,
        right: 1006,
        bottom: 762,
    };

    /// 1 | 2 side by side, then 2 cut into 2 over 3.
    fn three() -> Pane {
        let mut layout = Pane::Tab(1);
        assert!(layout.split(1, 2, true, true));
        assert!(layout.split(2, 3, false, true));
        layout
    }

    #[test]
    fn halves_share_the_area_around_the_line() {
        let [first, line, second] = halves(AREA, true, 0.5, 6);
        assert_eq!((first.left, first.right), (0, 500));
        assert_eq!((line.left, line.right), (500, 506));
        assert_eq!((second.left, second.right), (506, 1006));
        assert_eq!((first.top, second.bottom), (56, 762));

        let [first, line, second] = halves(AREA, false, 0.25, 6);
        assert_eq!((first.top, first.bottom), (56, 231));
        assert_eq!((line.top, line.bottom), (231, 237));
        assert_eq!((second.top, second.bottom), (237, 762));
    }

    #[test]
    fn nested_splits_lay_out_every_tab() {
        let layout = three();
        assert_eq!(layout.tabs(), vec![1, 2, 3]);
        let mut rects = Vec::new();
        layout.rects(AREA, 6, &mut rects);
        let rect = |id: u64| rects.iter().find(|(tab, _)| *tab == id).unwrap().1;
        assert_eq!((rect(1).left, rect(1).right, rect(1).bottom), (0, 500, 762));
        assert_eq!((rect(2).left, rect(2).top, rect(2).bottom), (506, 56, 406));
        assert_eq!((rect(3).left, rect(3).top, rect(3).bottom), (506, 412, 762));

        let mut lines = Vec::new();
        layout.lines(AREA, 6, &mut Vec::new(), &mut lines);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1].path, vec![true]);
        assert_eq!((lines[1].area.left, lines[1].side_by_side), (506, false));
    }

    #[test]
    fn a_tab_that_leaves_gives_its_space_to_the_other_side() {
        let layout = three();
        assert_eq!(layout.sibling_of(2), Some(3));
        assert_eq!(layout.sibling_of(1), Some(2));
        let rest = layout.clone().without(2).unwrap();
        assert_eq!(rest.tabs(), vec![1, 3]);
        assert!(matches!(
            rest,
            Pane::Split {
                side_by_side: true,
                ..
            }
        ));
        assert_eq!(rest.without(1), Some(Pane::Tab(3)));
        assert_eq!(Pane::Tab(4).without(4), None);
    }

    #[test]
    fn splits_are_found_by_path() {
        let mut layout = three();
        assert!(matches!(
            layout.node_mut(&[true]),
            Some(Pane::Split {
                side_by_side: false,
                ..
            })
        ));
        assert_eq!(layout.node_mut(&[false]), Some(&mut Pane::Tab(1)));
        assert_eq!(layout.node_mut(&[false, true]), None);
        // Splitting in front of a tab puts the new one first.
        let mut pair = Pane::Tab(5);
        pair.split(5, 6, true, false);
        assert_eq!(pair.tabs(), vec![6, 5]);
        assert!(!pair.split(9, 7, true, true));
    }

    #[test]
    fn swapping_trades_places_with_what_shares_the_line() {
        // 2 sits over 3: swapping 3 puts it on top, in the same right-hand column.
        let mut layout = three();
        assert!(layout.swap_beside(3));
        assert_eq!(layout.tabs(), vec![1, 3, 2]);
        // 1 shares its line with the 3-over-2 column: the column moves left.
        assert!(layout.swap_beside(1));
        assert_eq!(layout.tabs(), vec![3, 2, 1]);
        assert!(!layout.swap_beside(9));
    }

    #[test]
    fn wrapping_puts_a_tab_along_a_whole_edge() {
        let mut pair = Pane::Tab(1);
        pair.split(1, 2, true, true);
        let spanned = pair.with_edge(3, false, true);
        assert_eq!(spanned.tabs(), vec![1, 2, 3]);
        let mut rects = Vec::new();
        spanned.rects(AREA, 6, &mut rects);
        let three = rects.iter().find(|(id, _)| *id == 3).unwrap().1;
        assert_eq!((three.left, three.right, three.top), (0, 1006, 412));
    }

    #[test]
    fn exchanging_trades_places_or_replaces() {
        let mut layout = three();
        layout.exchange(1, 3);
        assert_eq!(layout.tabs(), vec![3, 2, 1]);
        layout.exchange(2, 7);
        assert_eq!(layout.tabs(), vec![3, 7, 1]);
    }

    #[test]
    fn turning_changes_only_the_split_a_tab_sits_in() {
        let mut layout = three();
        assert!(layout.turn_beside(2));
        let Pane::Split {
            side_by_side,
            second,
            ..
        } = &layout
        else {
            panic!("still a split");
        };
        assert!(*side_by_side);
        assert!(matches!(
            **second,
            Pane::Split {
                side_by_side: true,
                ..
            }
        ));
        assert!(layout.turn_beside(1));
        assert!(matches!(
            layout,
            Pane::Split {
                side_by_side: false,
                ..
            }
        ));
    }
}

#[cfg(test)]
mod even_tests {
    use super::Pane;

    fn row(side_by_side: bool, parts: &[Pane]) -> Pane {
        super::even_row(parts.to_vec(), side_by_side)
    }

    fn shares(pane: &Pane) -> Vec<(u64, f64)> {
        fn walk(pane: &Pane, share: f64, out: &mut Vec<(u64, f64)>) {
            match pane {
                Pane::Tab(id) => out.push((*id, share)),
                Pane::Split {
                    ratio,
                    first,
                    second,
                    ..
                } => {
                    walk(first, share * ratio, out);
                    walk(second, share * (1.0 - ratio), out);
                }
            }
        }
        let mut out = Vec::new();
        walk(pane, 1.0, &mut out);
        out
    }

    #[test]
    fn pages_added_beside_one_share_their_row_evenly() {
        let mut layout = Pane::Tab(1);
        assert!(layout.insert_even(1, 2, true, true));
        assert!(layout.insert_even(1, 3, true, true));
        assert_eq!(layout.tabs(), [1, 3, 2]);
        for (_, share) in shares(&layout) {
            assert!((share - 1.0 / 3.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_page_in_a_column_is_cut_when_added_beside() {
        // (1 above 2) beside 3: beside 1 cuts 1, the rest keep their place.
        let mut layout = row(
            true,
            &[row(false, &[Pane::Tab(1), Pane::Tab(2)]), Pane::Tab(3)],
        );
        assert!(layout.insert_even(1, 4, true, true));
        assert_eq!(layout.tabs(), [1, 4, 2, 3]);
        let Pane::Split { first, .. } = &layout else {
            panic!("not a split");
        };
        let Pane::Split { first: top, .. } = first.as_ref() else {
            panic!("not a split");
        };
        assert_eq!(top.tabs(), [1, 4]);
    }

    #[test]
    fn a_page_dropped_on_a_line_goes_there_evenly() {
        // 1 | (2 | 3), dropped on the line between 2 and 3.
        let mut layout = Pane::Split {
            side_by_side: true,
            ratio: 0.5,
            first: Box::new(Pane::Tab(1)),
            second: Box::new(row(true, &[Pane::Tab(2), Pane::Tab(3)])),
        };
        assert!(layout.insert_at_line(&[true], 4));
        assert_eq!(layout.tabs(), [1, 2, 4, 3]);
        for (_, share) in shares(&layout) {
            assert!((share - 0.25).abs() < 1e-9);
        }
        assert!(!layout
            .clone()
            .insert_at_line(&[false, false, false, false], 5));
    }

    #[test]
    fn the_pages_left_share_a_leaving_page_space_in_proportion() {
        let thirds = row(true, &[Pane::Tab(1), Pane::Tab(2), Pane::Tab(3)]);
        for leaving in [1, 2, 3] {
            let rest = thirds.clone().without(leaving).unwrap();
            for (_, share) in shares(&rest) {
                assert!((share - 0.5).abs() < 1e-9, "{leaving}: {rest:?}");
            }
        }
        // 1 at a half, 2 and 3 at a quarter: without 3, 1 keeps twice 2's size.
        let mut wide = Pane::Tab(1);
        wide.split(1, 2, true, true);
        wide.split(2, 3, true, true);
        let rest = wide.without(3).unwrap();
        let got = shares(&rest);
        assert!((got[0].1 - 2.0 / 3.0).abs() < 1e-9 && (got[1].1 - 1.0 / 3.0).abs() < 1e-9);
        // A page of a column inside a row: only the column changes.
        let mixed = row(
            true,
            &[
                row(false, &[Pane::Tab(1), Pane::Tab(2), Pane::Tab(3)]),
                Pane::Tab(4),
            ],
        );
        let got = shares(&mixed.without(2).unwrap());
        assert_eq!(got.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [1, 3, 4]);
        for (want, (_, share)) in [0.25, 0.25, 0.5].iter().zip(got) {
            assert!((share - want).abs() < 1e-9);
        }
    }

    #[test]
    fn a_page_dropped_on_an_outer_edge_joins_that_row_evenly() {
        let pair = row(true, &[Pane::Tab(1), Pane::Tab(2)]);
        let grown = pair.clone().with_edge(3, true, false);
        assert_eq!(grown.tabs(), [3, 1, 2]);
        for (_, share) in shares(&grown) {
            assert!((share - 1.0 / 3.0).abs() < 1e-9);
        }
        // Across the row it takes the whole bottom half.
        let under = pair.with_edge(3, false, true);
        assert_eq!(shares(&under).last().copied(), Some((3, 0.5)));
    }
}
