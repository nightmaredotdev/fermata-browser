//! Tabs and what the toolbar and shortcuts can do with them. Everything runs on the UI
//! thread: actions are queued through the message loop, and WebView2 reports views and
//! page events through callbacks on the same thread.

use crate::{
    customization::{self, CustomizationConfig},
    engine, glance, memory, panel, pip, privacy,
    split::{self, Pane},
    state::{self, Browser, Tab, View, ViewState, HOME_URL},
    toolbar, window,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};
use url::Url;
use webview2_com::CreateCoreWebView2ControllerCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Deferral, ICoreWebView2NewWindowRequestedEventArgs,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
};
use windows::Win32::Foundation::{E_POINTER, RECT};

const SLEEP_AFTER: Duration = Duration::from_secs(60);
/// How long a page counts as having sound after it went quiet: it is not frozen
/// meanwhile, and the picture-in-picture player keeps its controls.
pub const HEARD_FOR: Duration = Duration::from_secs(60);
/// How many background pages over the live-tab limit may wait, frozen, for
/// `SLEEP_AFTER` before sleeping; beyond that the oldest sleeps at once. Leaving a tab
/// so does not close its page right away (what was being done there survives a quick
/// look at another tab), while memory stays bounded.
const WAITING_MAX: usize = 3;
const PRESSURE_CHECK_EVERY: Duration = Duration::from_secs(15);
const MAX_CLOSED: usize = 10;
const PAUSE_MEDIA_SCRIPT: &str =
    r#"document.querySelectorAll('audio,video').forEach((media) => media.pause());"#;
const PAUSE_ANIMATIONS_SCRIPT: &str = r#"
(() => {
  let style = document.getElementById('__fermata_background_pause');
  if (!style) {
    style = document.createElement('style');
    style.id = '__fermata_background_pause';
    style.textContent = '*,*::before,*::after{animation-play-state:paused!important;transition:none!important}';
    document.documentElement.append(style);
  }
})();
"#;
const RESUME_ANIMATIONS_SCRIPT: &str =
    r#"document.getElementById('__fermata_background_pause')?.remove();"#;

/// What the toolbar, keyboard shortcuts and pages can ask for.
pub enum Action {
    NewTab,
    /// A new tab with its own cookie jar, like a private window.
    NewIsolatedTab,
    ReopenTab,
    /// Opens the page of a tab (the active one if `None`) again in a new tab beside it.
    Duplicate(Option<u64>),
    /// Reopens the tabs a crash left (see `recovery`).
    ReopenLeft,
    Activate(u64),
    Close(u64),
    CloseActive,
    /// A page closed its own window, such as a finished sign-in popup.
    ClosedByPage(u64),
    /// Work that may not run inside the engine callback that asks for it (see
    /// `window::post_action`).
    Later(Box<dyn FnOnce()>),
    /// Closes the link preview, if one is open.
    CloseGlance,
    /// Returns keyboard focus to the active page.
    FocusPage,
    /// Opens typed text in the active tab.
    Navigate(String),
    /// Activates the tab this many places away, wrapping around.
    Cycle(isize),
    Preferences(Box<CustomizationConfig>),
    /// Typing started in the address box of an empty tab: the engine and a hidden view
    /// start now, so the page opens without waiting for them.
    WarmUp,
    /// Typing ended without opening anything; the hidden view is dropped again.
    CoolDown,
    /// A tab dragged onto a page: the two share the page area.
    SplitWith {
        target: u64,
        dragged: u64,
        side_by_side: bool,
        after: bool,
    },
    /// Takes a tab (the active one if `None`) out of the split; the tab beside it takes
    /// its space.
    LeaveSplit(Option<u64>),
    /// Takes a tab out of the split and shows it alone (double-clicking its tab).
    PopOut(u64),
    /// Moves a tab (the active one if `None`) to the picture-in-picture window, or
    /// brings it back if it is already there.
    Pip(Option<u64>),
    /// Opens what was typed in the address box in a new tab in the picture-in-picture
    /// window (Ctrl+Enter), leaving the current page as it is.
    QuickLook(String),
    /// Mutes or unmutes a tab (the active one if `None`).
    ToggleMute(Option<u64>),
    /// Pauses what a tab plays, or plays it again.
    TogglePlay(u64),
    /// Turns a tab's sound up or down by a step (of 1.0).
    Volume(u64, f64),
    /// Sets a tab's volume (0.0 to 1.0), from the picture-in-picture player.
    SetVolume(u64, f64),
    /// Opens a page from this session's history, or switches to a tab showing it.
    OpenHistory(String),
    /// A link opened from another app (Fermata as the default browser): a new tab.
    OpenLink(String),
    /// Saves the kept sign-ins now (see `keep`).
    SaveSignIns,
    /// Starts the engine again, for what it reads only when it starts.
    RestartEngine,
    /// A tab dropped in the middle of a page of the split: it takes that page's place,
    /// trading places if it was on screen too.
    SwapWith {
        target: u64,
        dragged: u64,
    },
    /// Swaps the active tab with what shares its line.
    SwapSplit,
    /// Turns the split the active tab sits in: side by side or one above the other.
    TurnSplit,
    /// A line dragged to an edge: the side it squeezed closes.
    CloseSide {
        path: Vec<bool>,
        keep_first: bool,
    },
}

/// A popup waiting for its view; WebView2 loads the popup's page into it.
struct Popup {
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}

impl Popup {
    fn finish(self, core: Option<&ICoreWebView2>) {
        unsafe {
            if let Some(core) = core {
                let _ = self.args.SetNewWindow(core);
            }
            let _ = self.deferral.Complete();
        }
    }
}

type PendingPopup = Rc<RefCell<Option<Popup>>>;

fn finish_popup(popup: &PendingPopup, core: Option<&ICoreWebView2>) {
    if let Some(popup) = popup.borrow_mut().take() {
        popup.finish(core);
    }
}

/// Queues an action; it runs from the message loop, never inside another handler.
pub fn run(action: Action) {
    window::post_action(action);
}

/// Runs a queued action, then refreshes the toolbar and timers.
pub fn perform(action: Action) {
    if state::with(|browser| browser.closing).unwrap_or(true) {
        return;
    }
    if let Err(error) = perform_inner(action) {
        toolbar::toast(&error);
    }
    after_change();
}

/// A key combo bound to an action, pressed in a page or in the address box.
/// `from` is the tab whose page had the focus, if any: in the picture-in-picture
/// window, closing and the picture-in-picture shortcut apply to that page.
pub fn shortcut(name: &str, from: Option<u64>) {
    let in_pip = from.filter(|id| pip_tab() == Some(*id));
    let floating = in_pip.or(from.filter(|id| glance_tab() == Some(*id)));
    // From the picture-in-picture page, what shows in the main window brings it forward.
    let main_window = matches!(
        name,
        "focusAddress"
            | "customize"
            | "newTab"
            | "isolatedTab"
            | "find"
            | "history"
            | "bookmarks"
            | "downloads"
            | "notes"
            | "reopenTab"
            | "duplicateTab"
            | "pipBack"
    );
    if in_pip.is_some() && main_window {
        window::bring_to_front();
    }
    let action = match name {
        "focusAddress" => return toolbar::focus_address(),
        "customize" => return toolbar::show_settings(),
        "newTab" => Action::NewTab,
        "isolatedTab" => Action::NewIsolatedTab,
        "closeTab" => floating.map_or(Action::CloseActive, Action::Close),
        // From a link preview, the previewed page moves there; from the main window
        // with a page there, that page comes back.
        "pictureInPicture" => Action::Pip(floating),
        // As a middle-click on its strip; from its own page, the main window's page
        // gets the keyboard.
        "pipBack" => {
            if let Some(id) = pip_tab() {
                return_from_pip(id);
                if in_pip.is_some() {
                    run(Action::FocusPage);
                }
            }
            return;
        }
        "pipOverlay" => return toggle_overlay(),
        "toggleMute" => Action::ToggleMute(in_pip),
        // Typed in the address box as always; a floating page's matches show in it.
        "find" => {
            crate::find::target(floating);
            return toolbar::start_find();
        }
        "history" => return toolbar::start_list(crate::lists::Kind::History),
        "bookmarks" => return toolbar::start_list(crate::lists::Kind::Bookmarks),
        "downloads" => return toolbar::start_list(crate::lists::Kind::Downloads),
        "bookmark" => return toggle_bookmark(floating),
        "copyLink" => return copy_link(floating),
        "notes" => return crate::notes::toggle(),
        // From the picture-in-picture page, back to the main window's page.
        "nextTab" | "previousTab" if in_pip.is_some() => return focus_main(),
        "nextTab" => Action::Cycle(1),
        "previousTab" => Action::Cycle(-1),
        "reopenTab" => Action::ReopenTab,
        "duplicateTab" => Action::Duplicate(floating),
        "fillLogin" => return crate::keepass::fill(floating),
        "devTools" => return open_dev_tools(floating),
        "leaveSplit" => Action::LeaveSplit(None),
        "swapSplit" => Action::SwapSplit,
        "turnSplit" => Action::TurnSplit,
        _ => return,
    };
    run(action);
}

fn perform_inner(action: Action) -> Result<(), String> {
    match action {
        Action::Later(work) => work(),
        Action::NewTab => {
            open_tab(HOME_URL, None)?;
            // A new tab starts in the address bar, ready for typing.
            toolbar::focus_address();
        }
        Action::NewIsolatedTab => {
            let id = open_tab(HOME_URL, None)?;
            state::with(|browser| {
                if let Some(tab) = browser.tab(id) {
                    tab.jar = Some(id);
                }
            });
            toolbar::refresh();
            toolbar::focus_address();
        }
        Action::Duplicate(from) => duplicate(from)?,
        Action::ReopenTab => {
            match state::with(|browser| browser.closed.pop()).flatten() {
                // Back where it was on the strip.
                Some((url, index)) => {
                    let id = open_tab(&url, None)?;
                    state::with(|browser| {
                        let from = browser.tabs.iter().position(|tab| tab.id == id)?;
                        let tab = browser.tabs.remove(from);
                        browser.tabs.insert(index.min(browser.tabs.len()), tab);
                        Some(())
                    });
                }
                // Before any tab was closed, the tabs from last time, if a crash left some.
                None if crate::recovery::waiting() > 0 => reopen_left()?,
                None => {}
            }
        }
        Action::ReopenLeft => reopen_left()?,
        Action::Activate(id) => activate(id)?,
        Action::Close(id) => close_tab(id, true),
        Action::CloseActive => {
            if let Some(id) = active_id() {
                close_tab(id, true);
            }
        }
        Action::ClosedByPage(id) => close_tab(id, false),
        Action::CloseGlance => {
            if let Some(id) = glance_tab() {
                close_tab(id, false);
                focus_active();
            }
        }
        Action::FocusPage => {
            if let Some(id) = active_id() {
                activate(id)?;
            }
        }
        Action::Navigate(input) => {
            if let Some(id) = active_id() {
                navigate(id, &input)?;
            }
        }
        Action::Cycle(step) => cycle(step),
        Action::Preferences(config) => apply_preferences(*config)?,
        Action::WarmUp => {
            let empty = state::with(|browser| {
                browser
                    .active()
                    .filter(|tab| tab.is_empty() && !tab.has_view())
                    .map(|tab| tab.id)
            })
            .flatten();
            if let Some(id) = empty {
                request_view(id, None);
            }
        }
        Action::CoolDown => close_empty_views(true),
        Action::SplitWith {
            target,
            dragged,
            side_by_side,
            after,
        } => place(target, dragged, side_by_side, after, dragged)?,
        Action::LeaveSplit(id) => leave_split(id)?,
        Action::PopOut(id) => pop_out(id)?,
        Action::Pip(id) => picture_in_picture(id)?,
        Action::QuickLook(input) => quick_look(&input)?,
        Action::ToggleMute(id) => toggle_mute(id),
        Action::TogglePlay(id) => toggle_play(id),
        Action::Volume(id, step) => change_volume(id, step, None),
        Action::SetVolume(id, to) => change_volume(id, 0.0, Some(to)),
        Action::OpenHistory(url) => open_history(&url)?,
        Action::RestartEngine => restart_engine(),
        Action::SaveSignIns => {
            if let Some((id, view)) = active_view() {
                crate::keep::save(&view.core, id, || {});
            }
        }
        Action::OpenLink(url) => {
            open_here_or_new(&url)?;
            window::bring_to_front();
        }
        Action::SwapWith { target, dragged } => swap_with(target, dragged)?,
        Action::SwapSplit => change_split(Pane::swap_beside),
        Action::TurnSplit => change_split(Pane::turn_beside),
        Action::CloseSide { path, keep_first } => close_side(&path, keep_first)?,
    }
    Ok(())
}

/// Cuts `target`'s side in two, `new` right of or below it when `after`, and activates
/// `focus`. A tab already on screen moves. A target off screen starts a new split,
/// replacing the old one. Nothing happens with four pages on screen or no room to cut.
fn place(target: u64, new: u64, side_by_side: bool, after: bool, focus: u64) -> Result<(), String> {
    if target == new {
        return Ok(());
    }
    let placed = state::with(|browser| {
        let mut layout = browser
            .shown_split()
            .filter(|layout| layout.has(target))
            .cloned()
            .unwrap_or(Pane::Tab(target));
        if layout.has(new) {
            layout = layout.without(new)?;
        }
        if layout.tabs().len() >= split::MAX_PAGES
            || !split::has_room(&layout, target, side_by_side)
        {
            return None;
        }
        layout.split(target, new, side_by_side, after);
        browser.split = Some(layout);
        gather(browser);
        Some(())
    })
    .flatten();
    if placed.is_none() {
        return Ok(());
    }
    // A tab dragged from the picture-in-picture window joins the split.
    bring_back(new);
    leave_fullscreen();
    resize_views();
    window::repaint();
    activate(focus)
}

/// Alt+click on a tab puts it right of the active page (in a split, the one with the
/// frame), Alt+right-click below it, as in Firefox; with Ctrl too, left of or above it
/// (`after` false). That row or column is evened out (see `Pane::insert_even`). A tab
/// already in the split moves there.
pub fn split_beside(target: u64, id: u64, side_by_side: bool, after: bool) {
    arrange(id, side_by_side, |layout| {
        layout.insert_even(target, id, side_by_side, after)
    });
}

/// Shows a layout a dropped tab made (see `split::drop_at`, which checked it fits).
pub fn show_layout(layout: Pane, id: u64) {
    state::with(|browser| {
        browser.split = Some(layout);
        gather(browser);
    });
    joined(id);
}

/// Changes the layout on screen to take `id` (the active tab alone counts as a layout
/// of one), or says why it cannot: four pages already, or a page would get narrower
/// than the minimum.
fn arrange(id: u64, side_by_side: bool, change: impl FnOnce(&mut Pane) -> bool) {
    let result = state::with(|browser| {
        let active = browser.active()?.id;
        let mut layout = browser.shown_split().cloned().unwrap_or(Pane::Tab(active));
        if layout.has(id) {
            layout = layout.without(id)?;
        }
        if layout.tabs().len() >= split::MAX_PAGES {
            return Some(Err("A split holds up to four pages"));
        }
        let mut next = layout.clone();
        if !change(&mut next) || !split::fits(&layout, &next, side_by_side) {
            return Some(Err(
                "No room for another page there: widen the window or close a page",
            ));
        }
        browser.split = Some(next);
        gather(browser);
        Some(Ok(()))
    })
    .flatten();
    match result {
        Some(Ok(())) => joined(id),
        Some(Err(reason)) => toolbar::toast(reason),
        None => {}
    }
}

/// After `id` joined the split on screen: lays the pages out and activates it.
fn joined(id: u64) {
    // A tab from the picture-in-picture window joins the split.
    bring_back(id);
    leave_fullscreen();
    resize_views();
    window::repaint();
    if let Err(error) = activate(id) {
        toolbar::toast(&error);
    }
    toolbar::refresh();
}

/// Swaps or turns the split the active tab sits in (see `Pane::swap_beside` and
/// `Pane::turn_beside`).
fn change_split(change: fn(&mut Pane, u64) -> bool) {
    let changed = state::with(|browser| {
        let active = browser.active()?.id;
        browser.shown_split()?;
        let changed = change(browser.split.as_mut()?, active);
        gather(browser);
        changed.then_some(())
    })
    .flatten();
    if changed.is_some() {
        resize_views();
        window::repaint();
        toolbar::refresh();
    }
}

/// Puts the split's tabs next to each other in the strip, in their order on screen,
/// where the first of them was.
fn gather(browser: &mut Browser) {
    let Some(order) = browser.split.as_ref().map(Pane::tabs) else {
        return;
    };
    let Some(at) = browser.tabs.iter().position(|tab| order.contains(&tab.id)) else {
        return;
    };
    let (mut members, mut rest): (Vec<Tab>, Vec<Tab>) = browser
        .tabs
        .drain(..)
        .partition(|tab| order.contains(&tab.id));
    members.sort_by_key(|tab| order.iter().position(|id| *id == tab.id));
    rest.splice(at..at, members);
    browser.tabs = rest;
}

/// Takes the active tab out of the split, leaving it as a normal tab in the background.
fn leave_split(id: Option<u64>) -> Result<(), String> {
    let left = state::with(|browser| {
        let active = browser.active()?.id;
        let id = id.unwrap_or(active);
        let layout = browser.split.clone()?;
        let next = layout.sibling_of(id)?;
        browser.split = layout.without(id).filter(|rest| rest.tabs().len() > 1);
        Some((id == active).then_some(next))
    })
    .flatten();
    let Some(next) = left else {
        return Ok(());
    };
    resize_views();
    window::repaint();
    match next {
        Some(next) => activate(next),
        None => {
            sleep_pass();
            sync_views();
            Ok(())
        }
    }
}

/// Takes a tab out of the split and shows it alone; the split stays for the others.
fn pop_out(id: u64) -> Result<(), String> {
    let removed = state::with(|browser| {
        let layout = browser.split.clone().filter(|layout| layout.has(id))?;
        browser.split = layout.without(id).filter(|rest| rest.tabs().len() > 1);
        Some(())
    })
    .flatten();
    if removed.is_none() {
        return Ok(());
    }
    resize_views();
    window::repaint();
    activate(id)
}

/// A tab dropped in the middle of a page of the split takes that page's place; the
/// page's tab trades places with it, or leaves the split if the dropped tab was not on
/// screen.
fn swap_with(target: u64, dragged: u64) -> Result<(), String> {
    let swapped = state::with(|browser| {
        if !browser.shown_split()?.has(target) {
            return None;
        }
        browser.split.as_mut()?.exchange(target, dragged);
        Some(())
    })
    .flatten();
    if swapped.is_none() {
        return Ok(());
    }
    bring_back(dragged);
    resize_views();
    window::repaint();
    activate(dragged)
}

/// Closes the side a dragged line squeezed, with every tab in it.
fn close_side(path: &[bool], keep_first: bool) -> Result<(), String> {
    let next = state::with(|browser| {
        let active = browser.active()?.id;
        let layout = browser.split.as_mut()?;
        let kept = match layout.node_mut(path)? {
            Pane::Split { first, second, .. } => {
                if keep_first {
                    (**first).clone()
                } else {
                    (**second).clone()
                }
            }
            Pane::Tab(_) => return None,
        };
        *layout.node_mut(path)? = kept;
        let next = (!layout.has(active)).then(|| layout.first_tab());
        if matches!(layout, Pane::Tab(_)) {
            browser.split = None;
        }
        Some(next)
    })
    .flatten();
    resize_views();
    window::repaint();
    match next {
        Some(Some(id)) => activate(id),
        _ => {
            sleep_pass();
            sync_views();
            Ok(())
        }
    }
}

/// The tabs on screen: the active one, or every tab of the split it is in.
fn shown_ids(browser: &Browser) -> Vec<u64> {
    let mut shown = match (browser.shown_split(), browser.active()) {
        (Some(layout), _) => layout.tabs(),
        (None, Some(active)) => vec![active.id],
        (None, None) => Vec::new(),
    };
    shown.extend(browser.pip);
    shown.extend(browser.glance);
    shown
}

/// The tab in the link preview, if one is open.
/// A tab's live view, if it has one.
pub fn view_of(id: u64) -> Option<View> {
    state::with(|browser| browser.tabs.iter().find(|tab| tab.id == id)?.live_view()).flatten()
}

/// Picture-in-picture's overlay mode on or off (see `pip::overlay_on`).
fn toggle_overlay() {
    if pip::overlay() {
        pip::overlay_off();
        return;
    }
    let key =
        state::with(|browser| browser.config.shortcuts.pip_overlay.clone()).unwrap_or_default();
    match pip::overlay_on(&key) {
        Ok(()) => toolbar::toast(&format!(
            "Clicks now pass through picture-in-picture; {key} brings it back"
        )),
        Err(error) => toolbar::toast(&error),
    }
}

pub fn glance_tab() -> Option<u64> {
    state::with(|browser| browser.glance).flatten()
}

/// Opens a link in the preview over the page (see `glance`), replacing the one open.
/// The tab waits beside the page that opened it, kept out of the strip until it is
/// kept.
pub fn open_glance(url: Url, from: u64) {
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    if let Some(old) = glance_tab() {
        close_tab(old, false);
    }
    let id = state::with(|browser| {
        let index = browser.tabs.iter().position(|tab| tab.id == from)?;
        let id = browser.next_id;
        browser.next_id += 1;
        let url = url.to_string();
        let title = display_title_from_url(&url);
        let mut tab = Tab::new(id, url, title, false);
        tab.jar = jar_of(browser, Some(from));
        tab.opener = Some(from);
        browser.tabs.insert(index + 1, tab);
        browser.glance = Some(id);
        Some(id)
    })
    .flatten();
    let Some(id) = id else {
        return;
    };
    if glance::open().is_none() {
        close_tab(id, false);
        toolbar::toast("Could not open the preview.");
        return;
    }
    crate::uia::announce(window::hwnd(), "Link preview. Escape closes it.");
    request_view(id, None);
    toolbar::refresh();
}

/// Keeps the previewed page as a normal tab in the main window.
fn keep_glance(id: u64) {
    let view = state::with(|browser| {
        if browser.glance != Some(id) {
            return None;
        }
        browser.glance = None;
        Some(browser.tab(id).and_then(|tab| tab.live_view()))
    })
    .flatten();
    let Some(view) = view else {
        return;
    };
    if let Some(view) = view {
        unsafe {
            let _ = view.controller.SetIsVisible(false);
            let _ = view.controller.SetParentWindow(window::hwnd());
            let _ = view.controller.SetBounds(view_rect(id));
        }
        state::with(|browser| {
            if let Some(tab) = browser.tab(id) {
                tab.shown = false;
            }
        });
        privacy::check_hidden(&view.core, id);
    }
    glance::close();
}

/// The tab in the picture-in-picture window, if it is open.
pub fn pip_tab() -> Option<u64> {
    state::with(|browser| browser.pip).flatten()
}

pub fn tab_title(id: u64) -> Option<String> {
    state::with(|browser| {
        browser
            .tabs
            .iter()
            .find(|tab| tab.id == id)
            .map(|tab| tab.title.clone())
    })
    .flatten()
}

/// Moves a tab to the picture-in-picture window (replacing the one there, which goes
/// back to being a background tab), or brings it back if it is there already. The
/// main window moves on to the tab beside it. A tab without a page, or the only tab,
/// stays where it is.
fn picture_in_picture(id: Option<u64>) -> Result<(), String> {
    let Some(id) = id.or_else(pip_tab).or_else(active_id) else {
        return Ok(());
    };
    if pip_tab() == Some(id) {
        return activate(id);
    }
    let (has_page, alone) = state::with(|browser| {
        (
            browser
                .tabs
                .iter()
                .any(|tab| tab.id == id && !tab.is_empty()),
            browser.tabs.len() == 1,
        )
    })
    .unwrap_or((false, false));
    if !has_page {
        return Ok(());
    }
    // The only tab: a new empty one takes its place in the main window.
    if alone {
        open_tab(HOME_URL, None)?;
    }
    if let Some(old) = pip_tab() {
        bring_back(old);
    }
    if state::with(|browser| browser.fullscreen == Some(id)).unwrap_or(false) {
        leave_fullscreen();
    }
    let Some(window) = pip::open() else {
        return Err("Could not open the picture-in-picture window.".into());
    };
    let moved = state::with(|browser| {
        let index = browser.tabs.iter().position(|tab| tab.id == id)?;
        let tab = &browser.tabs[index];
        let (active, opener, view) = (tab.active, tab.opener, tab.live_view());
        let partner = browser
            .split
            .as_ref()
            .and_then(|split| split.sibling_of(id));
        if let Some(layout) = browser.split.take() {
            browser.split = layout.without(id).filter(|rest| rest.tabs().len() > 1);
        }
        browser.pip = Some(id);
        let from_glance = browser.glance == Some(id);
        if from_glance {
            browser.glance = None;
        }
        let next = active.then(|| {
            partner
                .or(opener)
                .filter(|other| browser.tabs.iter().any(|tab| tab.id == *other))
                .unwrap_or_else(|| browser.tabs[if index > 0 { index - 1 } else { 1 }].id)
        });
        Some((next, view, from_glance))
    })
    .flatten();
    let Some((next, view, from_glance)) = moved else {
        pip::close();
        return Ok(());
    };
    if let Some(view) = view {
        unsafe {
            let _ = view.controller.SetParentWindow(window);
        }
    }
    // Only once its page is out of the preview's panel.
    if from_glance {
        glance::close();
    }
    let title = tab_title(id).unwrap_or_default();
    crate::uia::announce(window::hwnd(), &format!("{title}, in picture-in-picture"));
    resize_views();
    window::repaint();
    match next {
        Some(next) => activate(next),
        None => {
            sleep_pass();
            wake_shown();
            sync_views();
            Ok(())
        }
    }
}

/// Puts the picture-in-picture tab back on the strip without showing it (dragged back
/// over the strip: it was placed, not chosen).
pub fn return_from_pip(id: u64) {
    if pip_tab() != Some(id) {
        return;
    }
    bring_back(id);
    sync_views();
    after_change();
}

/// Moves the tab in the picture-in-picture window back into the main window, hidden
/// until it is shown there, and closes the picture-in-picture window.
fn bring_back(id: u64) {
    let view = state::with(|browser| {
        if browser.pip != Some(id) {
            return None;
        }
        browser.pip = None;
        Some(browser.tab(id).and_then(|tab| tab.live_view()))
    })
    .flatten();
    let Some(view) = view else {
        return;
    };
    if let Some(view) = view {
        unsafe {
            let _ = view.controller.SetIsVisible(false);
            let _ = view.controller.SetParentWindow(window::hwnd());
            let _ = view.controller.SetBounds(view_rect(id));
        }
        state::with(|browser| {
            if let Some(tab) = browser.tab(id) {
                tab.shown = false;
            }
        });
        // Here by other ways than showing it (see `activate`), it just leaves full screen.
        privacy::leave_page_fullscreen(&view.core);
        privacy::check_hidden(&view.core, id);
    }
    pip::close();
}

/// Requests views for the tabs on screen that have a page but no view.
fn wake_shown() {
    let asleep = state::with(|browser| {
        shown_ids(browser)
            .into_iter()
            .filter(|id| {
                browser
                    .tabs
                    .iter()
                    .any(|tab| tab.id == *id && !tab.has_view() && !tab.is_empty())
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    for id in asleep {
        request_view(id, None);
    }
}

/// A click in a split page: it becomes the active tab.
pub fn view_focused(id: u64) {
    let other_pane = state::with(|browser| {
        browser.active().is_some_and(|tab| tab.id != id)
            && browser.shown_split().is_some_and(|split| split.has(id))
    })
    .unwrap_or(false);
    if other_pane {
        run(Action::Activate(id));
    }
}

/// Records a tab's page zoom so the toolbar can show it.
pub fn zoom_changed(id: u64, zoom: f64) {
    let changed = state::with(|browser| {
        let tab = browser.tab(id)?;
        let changed = tab.zoom != zoom;
        tab.zoom = zoom;
        Some(changed)
    })
    .flatten();
    if changed == Some(true) {
        toolbar::refresh();
    }
}

fn after_change() {
    // Tabs that left the split, or opened from one, never sit inside its group.
    state::with(gather);
    toolbar::refresh();
    arm_sleep_timer();
    if !has_views() {
        engine::release_soon();
    }
}

fn active_id() -> Option<u64> {
    state::with(|browser| browser.active().map(|tab| tab.id)).flatten()
}

/// Whether any tab has a view or is waiting for one; the engine runs only while so.
/// Whether the engine is needed: a tab has a view, or a download is saving.
pub fn has_views() -> bool {
    privacy::downloads_saving() > 0
        || state::with(|browser| browser.tabs.iter().any(Tab::has_view)).unwrap_or(false)
}

/// Downloads ended: the engine may stop if nothing else needs it.
pub fn downloads_ended() {
    if !has_views() {
        engine::release_soon();
    }
}

fn close_view(view: &View) {
    unsafe {
        let _ = view.controller.Close();
    }
}

/// Brings back the tabs a crash left, asleep, after the open ones; the one that was
/// active is shown (and loads). An untouched new tab is closed, as they replace it.
fn reopen_left() -> Result<(), String> {
    let tabs = crate::recovery::take();
    if tabs.is_empty() {
        return Ok(());
    }
    let (show, empty) = state::with(|browser| {
        let empty = match browser.tabs.as_slice() {
            [tab] if tab.url == HOME_URL && !tab.has_view() => Some(tab.id),
            _ => None,
        };
        let mut show = None;
        for (url, title, active) in tabs {
            let id = browser.next_id;
            browser.next_id += 1;
            let title = if title.is_empty() {
                display_title_from_url(&url)
            } else {
                title
            };
            browser.tabs.push(Tab::new(id, url, title, false));
            if active || show.is_none() {
                show = Some(id);
            }
        }
        (show, empty)
    })
    .ok_or("Browser state is unavailable.")?;
    if let Some(id) = show {
        activate(id)?;
    }
    if let Some(id) = empty {
        close_tab(id, false);
    }
    toolbar::refresh();
    Ok(())
}

/// Opens a tab's page again in a new active tab beside it, in the same cookie jar (an
/// isolated tab's copy shares its isolation). An empty tab gives a new empty tab.
fn duplicate(from: Option<u64>) -> Result<(), String> {
    let source = state::with(|browser| {
        let tab = match from {
            Some(id) => browser.tabs.iter().find(|tab| tab.id == id),
            None => browser.active(),
        }?;
        Some((tab.id, tab.url.clone()))
    })
    .flatten();
    let Some((source, url)) = source else {
        return Ok(());
    };
    let id = open_tab(&url, Some(source))?;
    // Placed and jarred as if opened from it, but not tied to it like a popup.
    state::with(|browser| {
        if let Some(tab) = browser.tab(id) {
            tab.opener = None;
        }
    });
    if url == HOME_URL {
        toolbar::focus_address();
    }
    Ok(())
}

/// Adds an active tab after `opener`, or at the end. Only tabs with a page get a view.
fn open_tab(url: &str, opener: Option<u64>) -> Result<u64, String> {
    leave_fullscreen();
    let id = state::with(|browser| insert_tab(browser, url, opener))
        .ok_or("Browser state is unavailable.")?;
    sleep_pass();
    if url != HOME_URL {
        request_view(id, None);
    }
    sync_views();
    Ok(id)
}

fn insert_tab(browser: &mut Browser, url: &str, opener: Option<u64>) -> u64 {
    let now = Instant::now();
    for tab in &mut browser.tabs {
        // The tab left counts as idle from now (see `activate`).
        if tab.active {
            tab.last_active = now;
        }
        tab.active = false;
    }
    let id = browser.next_id;
    browser.next_id += 1;
    let mut tab = Tab::new(id, url.to_owned(), display_title_from_url(url), true);
    tab.jar = jar_of(browser, opener);
    browser.recent.push(id);
    let position = opener
        .and_then(|opener| browser.tabs.iter().position(|other| other.id == opener))
        .map_or(browser.tabs.len(), |index| index + 1);
    tab.opener = opener;
    browser.tabs.insert(position, tab);
    id
}

/// Opens a sign-in or payment popup as an active tab still connected to its opener.
pub fn open_popup(
    opener: u64,
    url: Url,
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
) {
    let popup = Popup { args, deferral };
    let exists = state::with(|browser| browser.tabs.iter().any(|tab| tab.id == opener));
    if exists != Some(true) {
        popup.finish(None);
        queue_sleeping_tab(url, None, false);
        return;
    }
    leave_fullscreen();
    let Some(id) = state::with(|browser| insert_tab(browser, url.as_str(), Some(opener))) else {
        popup.finish(None);
        return;
    };
    request_view(id, Some(popup));
    sync_views();
    after_change();
}

/// Starts creating a view for a tab. The view loads the tab's address once ready,
/// unless it is a popup's, which WebView2 fills itself.
fn request_view(id: u64, popup: Option<Popup>) {
    let popup: PendingPopup = Rc::new(RefCell::new(popup));
    let token = state::with(|browser| {
        let token = browser.next_id;
        browser.next_id += 1;
        let tab = browser.tab(id)?;
        tab.view = ViewState::Pending(token);
        // A sleeping tab's page goes back to where it was scrolled (see `page_loaded`).
        tab.restore = tab.scroll.take();
        Some(token)
    })
    .flatten();
    let Some(token) = token else {
        finish_popup(&popup, None);
        return;
    };
    let jar = state::with(|browser| browser.tab(id).and_then(|tab| tab.jar)).flatten();
    engine::environment(Box::new(move |environment| {
        let environment = match environment {
            Ok(environment) => environment,
            Err(error) => return view_failed(id, token, &error, &popup),
        };
        let created = popup.clone();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                let controller = result.and_then(|()| controller.ok_or_else(|| E_POINTER.into()));
                view_created(id, token, controller, &created);
                Ok(())
            },
        ));
        let created = match jar {
            Some(jar) => create_isolated(&environment, id, jar, &handler),
            None => unsafe { environment.CreateCoreWebView2Controller(parent_of(id), &handler) },
        };
        if let Err(error) = created {
            view_failed(id, token, &view_error("create", &error), &popup);
        }
    }));
}

/// The cookie jar a tab opened from `opener` shares: the opener's, if it is isolated.
fn jar_of(browser: &mut Browser, opener: Option<u64>) -> Option<u64> {
    opener.and_then(|opener| browser.tab(opener)?.jar)
}

/// Makes the view of an isolated tab: an in-private profile of its own, so its cookies
/// and storage live only in memory and are gone once its last tab closes.
fn create_isolated(
    environment: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment,
    id: u64,
    jar: u64,
    handler: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> windows::core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment10;
    use windows::core::{Interface, HSTRING};
    unsafe {
        let environment: ICoreWebView2Environment10 = environment.cast()?;
        let options = environment.CreateCoreWebView2ControllerOptions()?;
        options.SetProfileName(&HSTRING::from(format!("Isolated{jar}")))?;
        options.SetIsInPrivateModeEnabled(true)?;
        environment.CreateCoreWebView2ControllerWithOptions(parent_of(id), &options, handler)
    }
}

/// Opens what was typed in a new tab shown in the picture-in-picture window, and
/// returns to the page.
fn quick_look(input: &str) -> Result<(), String> {
    let search = search_template();
    let target = normalize_input(input, &search)?;
    if target == HOME_URL {
        return Ok(());
    }
    let previous = active_id();
    let Some(id) = state::with(|browser| insert_tab(browser, &target, None)) else {
        return Ok(());
    };
    // insert_tab makes the new tab active; the page you were on stays active instead.
    state::with(|browser| {
        for tab in &mut browser.tabs {
            tab.active = Some(tab.id) == previous;
        }
    });
    picture_in_picture(Some(id))?;
    focus_active();
    Ok(())
}

/// The active tab and its live view, if it has one.
pub fn active_view() -> Option<(u64, View)> {
    state::with(|browser| {
        let tab = browser.active()?;
        Some((tab.id, tab.live_view()?))
    })
    .flatten()
}

/// How long a hidden page may keep running after it was hidden or finished loading,
/// so what it does right after loading (refusing a cookie banner) gets done.
const FREEZE_AFTER_MS: u32 = 10_000;

/// Hidden live pages with nothing to do are suspended: their scripts and timers stop
/// until they are shown. Pages playing or paused from the strip (whose sound controls
/// run scripts in them), quiet for less than `HEARD_FOR`, loading, in the
/// picture-in-picture window or the link preview keep running.
fn arm_freeze() {
    window::set_timer(window::FREEZE_TIMER, FREEZE_AFTER_MS);
}

pub fn freeze_timer() {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows::core::Interface;
    window::kill_timer(window::FREEZE_TIMER);
    let (views, quiet_soonest) = state::with(|browser| {
        let (pip, glance) = (browser.pip, browser.glance);
        let mut quiet_soonest = None::<Duration>;
        let views = browser
            .tabs
            .iter_mut()
            .filter(|tab| {
                !tab.shown
                    && !tab.loading
                    && !tab.frozen
                    && !tab.audible
                    && !tab.paused
                    && pip != Some(tab.id)
                    && glance != Some(tab.id)
            })
            .filter_map(|tab| {
                let view = tab.live_view()?;
                // Quiet only lately: looked at again once it has been quiet long enough.
                if let Some(left) = tab
                    .heard
                    .and_then(|heard| HEARD_FOR.checked_sub(heard.elapsed()))
                {
                    quiet_soonest = Some(quiet_soonest.map_or(left, |soonest| soonest.min(left)));
                    return None;
                }
                tab.frozen = true;
                Some((tab.id, view))
            })
            .collect::<Vec<_>>();
        (views, quiet_soonest)
    })
    .unwrap_or_default();
    if let Some(left) = quiet_soonest {
        window::set_timer(window::FREEZE_TIMER, left.as_millis() as u32 + 100);
    }
    for (id, view) in views {
        let Ok(core) = view.core.cast::<ICoreWebView2_3>() else {
            continue;
        };
        let suspend = move || unsafe {
            let _ = core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
        };
        // A kept site's page is saved first (its sign-in may have changed without a
        // page load); frozen, it could not be read.
        if crate::keep::kept_origin(&view.core).is_some() {
            crate::keep::save(&view.core, id, suspend);
        } else {
            suspend();
        }
    }
}

thread_local! {
    /// The engine runs in Windows' efficiency mode (see `minimized`).
    static EFFICIENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While the window is minimized and nothing plays, the engine's processes and Fermata's
/// own run in Windows' efficiency mode (EcoQoS): Windows runs them on slower, more
/// efficient cores and clock speeds. Restoring the window, or a page starting to play
/// sound, ends it.
pub fn minimized(on: bool) {
    let quiet = state::with(|browser| {
        browser.pip.is_none() && !browser.tabs.iter().any(|tab| tab.audible && !tab.muted)
    })
    .unwrap_or(false);
    let want = on && quiet;
    if EFFICIENT.replace(want) != want {
        set_efficiency(want);
        // The pages on screen are hidden from the engine too, as WebView2 advises for a
        // minimized app: it stops drawing them and uses as little memory as it can, as
        // for a tab in the background. They are shown again on restore.
        let views = state::with(|browser| {
            browser
                .tabs
                .iter()
                .filter(|tab| tab.shown)
                .filter_map(|tab| tab.live_view())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        for view in views {
            unsafe {
                let _ = view.controller.SetIsVisible(!want);
            }
            set_memory_target(&view, want);
        }
    }
}

fn set_efficiency(on: bool) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION,
    };
    // Off hands the choice back to Windows rather than forcing full speed.
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
        StateMask: if on {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    let apply = |process| unsafe {
        let _ = SetProcessInformation(
            process,
            ProcessPowerThrottling,
            &state as *const _ as *const std::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    };
    apply(unsafe { GetCurrentProcess() });
    for id in engine::process_ids() {
        if let Ok(process) = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, id) } {
            apply(process);
            unsafe {
                let _ = CloseHandle(process);
            }
        }
    }
}

/// How long a page stays marked as playing after its sound stops: the engine reports
/// every quiet moment of a video, and the tab's sound dot would flicker with them.
const QUIET_MS: u32 = 3000;

/// A page started or stopped playing sound. A stop counts once the page stays quiet for
/// `QUIET_MS`, timed by Windows with a timer of the tab's own (see `window::QUIET_TIMERS`).
pub fn audio_changed(id: u64, playing: bool) {
    let timer = window::QUIET_TIMERS + id as usize;
    window::kill_timer(timer);
    let audible = state::with(|browser| browser.tab(id).is_some_and(|tab| tab.audible));
    if !playing && audible == Some(true) {
        window::set_timer(timer, QUIET_MS);
        return;
    }
    sound_changed(id, playing);
}

/// A tab stayed quiet for `QUIET_MS`.
pub fn quiet_timer(id: u64) {
    window::kill_timer(window::QUIET_TIMERS + id as usize);
    sound_changed(id, false);
}

fn sound_changed(id: u64, playing: bool) {
    // Sound needs full speed.
    if playing && EFFICIENT.replace(false) {
        set_efficiency(false);
    }
    let changed = state::with(|browser| {
        let tab = browser.tab(id)?;
        let changed = tab.audible != playing;
        if changed && !playing {
            tab.heard = Some(Instant::now());
        }
        // Played again from the page itself.
        if playing {
            tab.paused = false;
        }
        tab.audible = playing;
        Some((changed, tab.live_view().filter(|_| changed && playing)))
    })
    .flatten();
    let Some((changed, started)) = changed else {
        return;
    };
    // Finds its players now, so the first click on its sound controls answers at once.
    if let Some(view) = started {
        privacy::prime_media(&view.core, id);
    }
    if changed {
        // Gone quiet in the background: frozen once quiet for `HEARD_FOR`.
        if !playing {
            arm_freeze();
        }
        arm_sleep_timer();
        toolbar::refresh();
    }
}

/// Pauses a tab's media from its sound mark, or plays it again. A muted tab that is
/// silent and not paused is unmuted instead, as there is nothing to pause.
fn toggle_play(id: u64) {
    let found = state::with(|browser| {
        let tab = browser.tab(id)?;
        let view = tab.live_view()?;
        let resume = tab.paused;
        if !resume && !tab.audible {
            return Some(None);
        }
        tab.paused = !resume;
        Some(Some((view, resume)))
    })
    .flatten();
    match found {
        Some(Some((view, resume))) => {
            if resume {
                privacy::resume_media(&view.core, id);
            } else {
                privacy::pause_media(&view.core, id);
            }
            toolbar::refresh();
        }
        Some(None) => toggle_mute(Some(id)),
        None => {}
    }
}

/// Changes a tab's volume and shows the new level: in the picture-in-picture window if
/// the tab is there, otherwise in the toolbar.
fn change_volume(id: u64, step: f64, to: Option<f64>) {
    let Some((view, audible)) = state::with(|browser| {
        let tab = browser.tab(id)?;
        Some((tab.live_view()?, tab.audible))
    })
    .flatten() else {
        return;
    };
    let in_pip = pip_tab() == Some(id);
    // The picture-in-picture strip shows the expected level at once, then the real one.
    if in_pip && to.is_none() {
        if let Some(volume) = pip::volume() {
            let next = (f64::from(volume) + step * 100.0).max(f64::from(volume.min(10)));
            pip::show_volume(next.clamp(0.0, 100.0) as u32, true);
        }
    }
    privacy::change_volume(&view.core, id, step, to, audible, move |percent| {
        if in_pip {
            pip::show_volume(percent, to.is_none() && pip::volume().is_none());
        } else {
            toolbar::toast(&format!("Volume {percent}%"));
        }
    });
}

/// Moves a tab just past the split's group of tabs in the strip: after its last tab, or
/// before its first.
pub fn move_past_split(id: u64, after: bool) {
    let moved = state::with(|browser| {
        let group = browser.split.as_ref()?.tabs();
        if group.contains(&id) {
            return None;
        }
        let first = browser
            .tabs
            .iter()
            .position(|tab| group.contains(&tab.id))?;
        let last = browser
            .tabs
            .iter()
            .rposition(|tab| group.contains(&tab.id))?;
        let from = browser.tabs.iter().position(|tab| tab.id == id)?;
        // Where it goes once taken out of the list.
        let to = match (after, from < first) {
            (true, true) => last,
            (true, false) => last + 1,
            (false, true) => first - 1,
            (false, false) => first,
        };
        if to == from {
            return None;
        }
        let tab = browser.tabs.remove(from);
        browser.tabs.insert(to, tab);
        Some(())
    })
    .flatten();
    if moved.is_some() {
        toolbar::refresh();
    }
}

/// Moves a tab to where `target` is in the strip (after it when moving right, before it
/// when moving left).
pub fn move_tab(id: u64, target: u64) {
    let moved = state::with(|browser| {
        let from = browser.tabs.iter().position(|tab| tab.id == id)?;
        let to = browser.tabs.iter().position(|tab| tab.id == target)?;
        let tab = browser.tabs.remove(from);
        browser.tabs.insert(to, tab);
        Some(())
    })
    .flatten();
    if moved.is_some() {
        toolbar::refresh();
    }
}

/// The picture-in-picture tab and its view.
fn pip_view() -> Option<(u64, View)> {
    state::with(|browser| {
        let id = browser.pip?;
        Some((id, browser.tab(id)?.live_view()?))
    })
    .flatten()
}

/// Reads what the picture-in-picture tab plays, for its player (see `pip`).
pub fn read_now_playing(look_again: bool) {
    if let Some((id, view)) = pip_view() {
        privacy::now_playing(&view.core, id, look_again, pip::show_playing);
    }
}

/// Runs one of the picture-in-picture page's media actions ("previoustrack",
/// "nexttrack"), then reads what plays.
pub fn pip_media_action(action: &str) {
    if let Some((_, view)) = pip_view() {
        privacy::media_action(&view.core, action);
        read_now_playing(false);
    }
}

/// The player's play button: pauses what plays, plays again what Fermata paused, or
/// plays what the page paused itself (`playing` says what the page last reported).
pub fn pip_play_pause(playing: bool) {
    let Some((id, view)) = pip_view() else {
        return;
    };
    let paused_by_fermata =
        state::with(|browser| browser.tab(id).is_some_and(|tab| tab.paused)).unwrap_or(false);
    if playing || paused_by_fermata {
        return run(Action::TogglePlay(id));
    }
    privacy::play_media(&view.core, id);
    read_now_playing(false);
}

/// Moves the picture-in-picture page's media to `seconds`.
pub fn pip_seek(seconds: f64) {
    if let Some((id, view)) = pip_view() {
        privacy::seek_media(&view.core, id, seconds);
    }
}

/// Reads the picture-in-picture tab's volume for its player, without changing it.
pub fn read_pip_volume() {
    let view = state::with(|browser| {
        let id = browser.pip?;
        Some((id, browser.tab(id)?.live_view()?))
    })
    .flatten();
    if let Some((id, view)) = view {
        privacy::change_volume(&view.core, id, 0.0, None, false, |percent| {
            pip::show_volume(percent, false);
        });
    }
}

fn toggle_mute(id: Option<u64>) {
    let Some(id) = id.or_else(active_id) else {
        return;
    };
    let muted = state::with(|browser| {
        let tab = browser.tab(id)?;
        tab.muted = !tab.muted;
        Some((tab.muted, tab.live_view()))
    })
    .flatten();
    if let Some((muted, Some(view))) = muted {
        set_muted(&view, muted);
    }
}

/// A page that stays live while hidden asks the engine to use as little memory as it
/// can (dropping caches and such); shown again, it goes back to normal.
fn set_memory_target(view: &View, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows::core::Interface;
    let level = if low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    if let Ok(core) = view.core.cast::<ICoreWebView2_19>() {
        unsafe {
            let _ = core.SetMemoryUsageTargetLevel(level);
        }
    }
}

fn set_muted(view: &View, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows::core::Interface;
    if let Ok(core) = view.core.cast::<ICoreWebView2_8>() {
        unsafe {
            let _ = core.SetIsMuted(muted);
        }
    }
}

/// The rows `Ctrl+Tab` goes through: the tabs in strip order, a split as one row, and
/// last the picture-in-picture tab, which is focused where it is, not brought back.
fn cycle_rows(browser: &Browser) -> Vec<Vec<u64>> {
    let mut rows: Vec<Vec<u64>> = Vec::new();
    let mut last_grouped = false;
    for tab in &browser.tabs {
        if browser.pip == Some(tab.id) || browser.glance == Some(tab.id) {
            continue;
        }
        let grouped = browser
            .split
            .as_ref()
            .is_some_and(|split| split.has(tab.id));
        match rows.last_mut() {
            Some(row) if grouped && last_grouped => row.push(tab.id),
            _ => rows.push(vec![tab.id]),
        }
        last_grouped = grouped;
    }
    if let Some(pip) = browser.pip {
        rows.push(vec![pip]);
    }
    rows
}

struct Cycling {
    rows: Vec<Vec<u64>>,
    target: usize,
    started: Instant,
    shown: bool,
}

thread_local! {
    /// `Ctrl+Tab` in progress: the switch happens once the keys are released.
    static CYCLING: RefCell<Option<Cycling>> = const { RefCell::new(None) };
}

/// The list appears only if the keys are still held after this long, so a quick
/// `Ctrl+Tab` switches without it flashing up.
const CYCLE_PANEL_AFTER: Duration = Duration::from_millis(120);

/// `Ctrl+Tab` / `Ctrl+Shift+Tab`: marks the next or previous row; the tab switches when
/// the keys are released (see `cycle_timer`).
fn cycle(step: isize) {
    let moved = CYCLING.with(|cell| {
        let mut cell = cell.borrow_mut();
        let cycling = cell.as_mut()?;
        let count = cycling.rows.len() as isize;
        cycling.target = (cycling.target as isize + step).rem_euclid(count) as usize;
        Some((cycling.shown, cycling.target))
    });
    if let Some((shown, target)) = moved {
        if shown {
            panel::set_highlight(target);
        }
        return;
    }
    let Some(rows) = state::with(|browser| cycle_rows(browser)) else {
        return;
    };
    let current = state::with(|browser| {
        let active = browser.active()?.id;
        rows.iter().position(|row| row.contains(&active))
    })
    .flatten()
    .unwrap_or(0);
    if rows.len() < 2 {
        return;
    }
    let target = (current as isize + step).rem_euclid(rows.len() as isize) as usize;
    CYCLING.with(|cell| {
        *cell.borrow_mut() = Some(Cycling {
            rows,
            target,
            started: Instant::now(),
            shown: false,
        })
    });
    window::set_timer(window::CYCLE_TIMER, 30);
}

/// Watches the held keys while `Ctrl+Tab` is in progress.
pub fn cycle_timer() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    };
    let held = [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0);
    if !held {
        commit_cycle(None);
        return;
    }
    let show = CYCLING.with(|cell| {
        let mut cell = cell.borrow_mut();
        let cycling = cell.as_mut()?;
        if cycling.shown || cycling.started.elapsed() < CYCLE_PANEL_AFTER {
            return None;
        }
        cycling.shown = true;
        Some((cycling.rows.clone(), cycling.target))
    });
    if let Some((rows, target)) = show {
        let panel_rows = state::with(|browser| {
            rows.iter()
                .map(|row| {
                    let tabs: Vec<&Tab> = row
                        .iter()
                        .filter_map(|id| browser.tabs.iter().find(|tab| tab.id == *id))
                        .collect();
                    let in_pip = browser.pip.is_some_and(|pip| row == &vec![pip]);
                    panel::Row {
                        title: tabs
                            .iter()
                            .map(|tab| tab.title.as_str())
                            .collect::<Vec<_>>()
                            .join("  |  "),
                        detail: if in_pip {
                            "picture-in-picture".to_owned()
                        } else {
                            String::new()
                        },
                        dot: Some(tabs.iter().any(|tab| tab.has_view() || tab.is_empty())),
                    }
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        panel::show(panel::Kind::Tabs, panel_rows, target);
    }
}

/// Ends `Ctrl+Tab`, switching to the marked row (or `row`, when one was clicked).
fn commit_cycle(row: Option<usize>) {
    window::kill_timer(window::CYCLE_TIMER);
    panel::hide(panel::Kind::Tabs);
    let Some(cycling) = CYCLING.with(|cell| cell.borrow_mut().take()) else {
        return;
    };
    let Some(ids) = cycling.rows.get(row.unwrap_or(cycling.target)) else {
        return;
    };
    // In a split, the page last used there becomes the active one.
    let chosen = state::with(|browser| {
        browser
            .tabs
            .iter()
            .filter(|tab| ids.contains(&tab.id))
            .max_by_key(|tab| tab.last_active)
            .map(|tab| tab.id)
    })
    .flatten();
    match chosen {
        Some(id) if pip_tab() == Some(id) => {
            if let Some(hwnd) = pip::hwnd() {
                // Its window puts the keyboard in the page once active (see `focus_pip`).
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
                }
            }
        }
        Some(id) => run(Action::Activate(id)),
        None => {}
    }
}

/// The picture-in-picture window became active (`Ctrl+Tab` to it, Windows' `Alt+Tab`,
/// a click): the keyboard goes to its page, so `Space` pauses a video.
pub fn focus_pip() {
    let view =
        state::with(|browser| browser.pip.and_then(|id| browser.tab(id)?.live_view())).flatten();
    if let Some(view) = view {
        unsafe {
            let _ = view
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
}

/// From the picture-in-picture page back to the main window and its page.
fn focus_main() {
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow(window::hwnd());
    }
    focus_active();
}

/// A row of the list was clicked.
pub fn panel_clicked(kind: panel::Kind, row: usize, right: bool) {
    match kind {
        panel::Kind::Tabs => commit_cycle(Some(row)),
        kind => crate::lists::clicked(kind, row, right),
    }
}

/// Records a page in this session's history (kept only in memory).
fn remember_visit(browser: &mut Browser, url: &str, title: &str) {
    const MAX_HISTORY: usize = 200;
    browser.history.retain(|(address, _)| address != url);
    if browser.history.len() == MAX_HISTORY {
        browser.history.remove(0);
    }
    browser.history.push((url.to_owned(), title.to_owned()));
}

/// A web address another app asked Fermata to open, checked: only http(s).
pub fn web_link(text: &str) -> Option<String> {
    let url = Url::parse(text.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}

/// The active tab's address and title, if it shows a web page.
pub fn active_page() -> Option<(String, String, bool)> {
    page_of(None)
}

/// A tab's page (the active one's for `None`): address, title and whether it is
/// isolated; web pages only.
fn page_of(id: Option<u64>) -> Option<(String, String, bool)> {
    state::with(|browser| {
        let tab = browser
            .tabs
            .iter()
            .find(|tab| id.map_or(tab.active, |id| tab.id == id))?;
        matches!(Url::parse(&tab.url).ok()?.scheme(), "http" | "https")
            .then(|| (tab.url.clone(), tab.title.clone(), tab.jar.is_some()))
    })
    .flatten()
}

/// Bookmarks the page (the active one's for `None`), or removes its bookmark.
pub fn toggle_bookmark(id: Option<u64>) {
    let Some((url, title, _)) = page_of(id) else {
        return toolbar::toast("Only web pages can be bookmarked.");
    };
    match crate::bookmarks::toggle(&url, &title) {
        Ok(true) => toolbar::toast("Bookmarked"),
        Ok(false) => toolbar::toast("Bookmark removed"),
        Err(error) => toolbar::toast(&error),
    }
}

fn copy_link(id: Option<u64>) {
    if let Some((url, _, _)) = page_of(id) {
        crate::clipboard::copy(&url);
        toolbar::toast("Link copied");
    }
}

/// The active page's site, for keeping it signed in (not from an isolated tab).
pub fn active_site() -> Option<String> {
    let (url, _, isolated) = active_page()?;
    let site = crate::site::site_of(&Url::parse(&url).ok()?);
    (!isolated && !site.is_empty()).then_some(site)
}

/// Keeps `site` signed in after Fermata closes, or stops keeping it.
pub fn toggle_keep_signed_in(site: &str) {
    let Some(mut config) = state::with(|browser| browser.config.clone()) else {
        return;
    };
    let kept = &mut config.privacy.keep_signed_in;
    let keeping = !kept.iter().any(|kept| kept == site);
    if keeping {
        kept.push(site.to_owned());
        kept.sort_unstable();
    } else {
        kept.retain(|kept| kept != site);
    }
    run(Action::Preferences(Box::new(config)));
    toolbar::toast(&if keeping {
        format!("{site} stays signed in")
    } else {
        format!("{site} is signed out when Fermata closes")
    });
    // Saved now (after the new list applies), so the choice holds even if Fermata does
    // not close normally.
    run(Action::SaveSignIns);
}

/// Turns uBlock Origin Lite off on `site`, or back on; its page reloads once Lite has
/// it.
pub fn toggle_blocking_on(site: &str) {
    let Some(mut config) = state::with(|browser| browser.config.clone()) else {
        return;
    };
    let sites = &mut config.privacy.unblocked_sites;
    let off = !sites.iter().any(|known| known == site);
    if off {
        sites.push(site.to_owned());
        sites.sort_unstable();
    } else {
        sites.retain(|known| known != site);
    }
    run(Action::Preferences(Box::new(config)));
    toolbar::toast(&if off {
        format!("Blocking is off on {site}")
    } else {
        format!("Blocking is back on for {site}")
    });
    let shown = site.to_owned();
    crate::ublock::set_sites(
        vec![(site.to_owned(), off)],
        Box::new(move || {
            if active_site().as_deref() == Some(shown.as_str()) {
                if let Some((_, view)) = active_view() {
                    unsafe {
                        let _ = view.core.Reload();
                    }
                }
            }
        }),
    );
}

/// Remembers a site's answer to a permission request, or forgets it (`None`), so the
/// site is asked again.
pub fn remember_permission(site: &str, name: &str, answer: Option<bool>) {
    let Some(mut config) = state::with(|browser| browser.config.clone()) else {
        return;
    };
    let answers = &mut config.privacy.site_permissions;
    answers.retain(|entry| {
        crate::customization::site_permission(entry)
            .is_none_or(|(known_site, known_name, _)| (known_site, known_name) != (site, name))
    });
    if let Some(allowed) = answer {
        if answers.len() >= 2000 {
            return;
        }
        let word = if allowed { "allow" } else { "refuse" };
        answers.push(format!("{site} {name} {word}"));
        answers.sort_unstable();
    }
    run(Action::Preferences(Box::new(config)));
}

/// The host of the active page, for the menu's HTTPS exception.
pub fn active_host() -> Option<String> {
    let (url, _, _) = active_page()?;
    Some(Url::parse(&url).ok()?.host_str()?.to_owned())
}

/// Lets `host` load over plain HTTP although strict HTTPS is on, or stops letting it.
/// Allowed, the page strict HTTPS refused in the active tab loads.
pub fn toggle_plain_http(host: &str) {
    let Some(mut config) = state::with(|browser| browser.config.clone()) else {
        return;
    };
    let sites = &mut config.privacy.plain_http_sites;
    let allowing = !sites.iter().any(|site| site == host);
    if allowing {
        if sites.len() >= 500 {
            return;
        }
        sites.push(host.to_owned());
        sites.sort_unstable();
    } else {
        sites.retain(|site| site != host);
    }
    run(Action::Preferences(Box::new(config)));
    toolbar::toast(&if allowing {
        format!("{host} may load without HTTPS")
    } else {
        format!("{host} must use HTTPS again")
    });
    if let (true, Some(page)) = (allowing, privacy::refused_page(host)) {
        if active_host().as_deref() == Some(host) {
            if let Some((_, view)) = active_view() {
                unsafe {
                    let _ = view
                        .core
                        .Navigate(&windows::core::HSTRING::from(page.as_str()));
                }
            }
        }
    }
}

/// Switches to a tab showing `url`, or opens it in a new tab.
fn open_history(url: &str) -> Result<(), String> {
    let open = state::with(|browser| {
        browser
            .tabs
            .iter()
            .find(|tab| {
                tab.url == url && browser.pip != Some(tab.id) && browser.glance != Some(tab.id)
            })
            .map(|tab| tab.id)
    })
    .flatten();
    match open {
        Some(id) => activate(id),
        None => open_here_or_new(url),
    }
}

/// Opens `url` in the active tab when it is a new one still empty, else in a new tab.
fn open_here_or_new(url: &str) -> Result<(), String> {
    let empty = state::with(|browser| {
        browser
            .active()
            .filter(|tab| tab.is_empty() && browser.pip != Some(tab.id))
            .map(|tab| tab.id)
    })
    .flatten();
    match empty {
        Some(id) => navigate(id, url)?,
        None => {
            open_tab(url, None)?;
        }
    }
    focus_active();
    Ok(())
}

/// The window a tab's view lives in: the picture-in-picture window or the main one.
fn parent_of(id: u64) -> windows::Win32::Foundation::HWND {
    if glance_tab() == Some(id) {
        if let Some(panel) = glance::hwnd() {
            return panel;
        }
    }
    pip_tab()
        .filter(|pip| *pip == id)
        .and_then(|_| pip::hwnd())
        .unwrap_or_else(window::hwnd)
}

fn is_pending(id: u64, token: u64) -> bool {
    state::with(|browser| {
        browser
            .tab(id)
            .is_some_and(|tab| matches!(tab.view, ViewState::Pending(t) if t == token))
            && !browser.closing
    })
    .unwrap_or(false)
}

/// What a tab says when its view could not be made (`doing`: "create" or "secure").
/// A WebView2 too old for a feature Fermata needs lacks that feature's interface
/// (`E_NOINTERFACE`), which only updating WebView2 fixes, so it says so.
fn view_error(doing: &str, error: &windows::core::Error) -> String {
    if error.code() == windows::Win32::Foundation::E_NOINTERFACE {
        "WebView2 is too old: update it in Windows Update.".into()
    } else {
        format!("Could not {doing} the tab view: {error}")
    }
}

fn view_failed(id: u64, token: u64, error: &str, popup: &PendingPopup) {
    finish_popup(popup, None);
    if is_pending(id, token) {
        state::with(|browser| {
            if let Some(tab) = browser.tab(id) {
                tab.view = ViewState::None;
                tab.loading = false;
            }
        });
        toolbar::toast(error);
    }
    // With its last view closed the engine exits; stopped on purpose, that is not taken
    // for a crash, which would reopen the page, fail again, and loop.
    if !has_views() {
        engine::stop_now();
    }
    after_change();
}

fn view_created(
    id: u64,
    token: u64,
    controller: windows::core::Result<
        webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    >,
    popup: &PendingPopup,
) {
    let view = controller.and_then(|controller| {
        let core = unsafe { controller.CoreWebView2()? };
        Ok(View { controller, core })
    });
    let view = match view {
        Ok(view) => view,
        Err(error) => return view_failed(id, token, &view_error("create", &error), popup),
    };
    if !is_pending(id, token) {
        // The tab was closed, put to sleep or emptied while its view was being made.
        close_view(&view);
        finish_popup(popup, None);
        after_change();
        return;
    }
    // A view without Fermata's protections is never used.
    if let Err(error) = privacy::harden(&view, id, toolbar::view_background()) {
        close_view(&view);
        return view_failed(id, token, &view_error("secure", &error), popup);
    }
    let (url, zoom, muted) = state::with(|browser| {
        let tab = browser.tab(id)?;
        tab.view = ViewState::Live(view.clone());
        tab.shown = false;
        tab.audible = false;
        tab.paused = false;
        Some((tab.url.clone(), tab.zoom, tab.muted))
    })
    .flatten()
    .unwrap_or_else(|| (String::new(), 1.0, false));
    if muted {
        set_muted(&view, true);
    }
    unsafe {
        let _ = view.controller.SetBounds(view_rect(id));
        let _ = view.controller.SetIsVisible(false);
        // A tab that slept keeps the zoom it had.
        if zoom != 1.0 {
            let _ = view.controller.SetZoomFactor(zoom);
        }
    }
    if popup.borrow().is_some() {
        finish_popup(popup, Some(&view.core));
    } else {
        // Every new view loads it, including the empty one made while typing.
        let (core, address) = (view.core.clone(), url.clone());
        crate::ublock::before_first_page(&view.core, move || {
            if address != HOME_URL {
                unsafe {
                    let _ = core.Navigate(&windows::core::HSTRING::from(address.as_str()));
                }
            }
        });
    }
    sync_views();
    if (active_id() == Some(id) || glance_tab() == Some(id)) && url != HOME_URL {
        focus_active();
    }
    after_change();
}

thread_local! {
    /// A page in picture-in-picture or a link preview, full screen, on its way back as a
    /// tab: since when, and whether it is ready to come.
    static HELD: std::cell::Cell<Option<(u64, Instant, bool)>> = const { std::cell::Cell::new(None) };
}

/// How long at most a page waits to leave full screen before coming back as a tab.
const HELD_MAX: Duration = Duration::from_secs(2);

fn held() -> Option<u64> {
    HELD.get().map(|(id, _, _)| id)
}

/// Looks again at the page on its way back: it comes as a tab once nothing in it is
/// full screen and no video covers it (pages lay their player out again a moment after
/// leaving full screen, and only while they show, so it waits where it is), or after
/// `HELD_MAX`.
pub fn check_held() {
    window::kill_timer(window::HELD_TIMER);
    let Some((id, since, ready)) = HELD.get() else {
        return;
    };
    let view = state::with(|browser| browser.tab(id).and_then(|tab| tab.live_view())).flatten();
    let Some(view) = view.filter(|_| !ready && since.elapsed() < HELD_MAX) else {
        HELD.set(None);
        let _ = activate_now(id);
        after_change();
        return;
    };
    const COVERED: &str = "!!document.fullscreenElement||[...document.querySelectorAll('video')]\
        .some(v=>{const r=v.getBoundingClientRect();return r.width>=innerWidth-2&&r.height>=innerHeight-2})";
    let ask = crate::json::json!({ "expression": COVERED, "returnByValue": true });
    privacy::devtools(&view.core, "Runtime.evaluate", ask, move |_, reply| {
        if HELD.get().is_none_or(|(held, _, _)| held != id) {
            return;
        }
        if !reply.is_some_and(|reply| reply["result"]["value"] == true) {
            HELD.set(Some((id, since, true)));
        }
        // On, from the window's own messages rather than inside the page's reply.
        window::set_timer(
            window::HELD_TIMER,
            if HELD.get().is_some_and(|held| held.2) {
                1
            } else {
                50
            },
        );
    });
}

/// Shows the active tab's view (and the rest of its split) and hides and pauses the
/// others. A fullscreen page hides its partner. Hidden views of empty background tabs
/// (left from typing) are dropped.
fn sync_views() {
    close_empty_views(false);
    let changes = state::with(|browser| {
        let shown = shown_ids(browser);
        let fullscreen = browser.fullscreen;
        let pip = browser.pip;
        // The picture-in-picture page is hidden behind its player, which reads it
        // through the engine.
        let player = pip::player_shown();
        browser
            .tabs
            .iter_mut()
            .filter_map(|tab| {
                let in_pip = pip == Some(tab.id);
                let want = shown.contains(&tab.id)
                    && !tab.is_empty()
                    && (fullscreen.is_none_or(|id| id == tab.id) || in_pip)
                    && !(in_pip && player);
                let view = tab.live_view()?;
                // A page playing sound keeps playing in the background, and the
                // player's page keeps playing (or staying paused) as it was.
                let playing = (tab.audible && !tab.muted) || in_pip;
                (tab.shown != want).then(|| {
                    tab.shown = want;
                    if want {
                        // The engine resumes a suspended page when it is shown.
                        tab.frozen = false;
                    }
                    // Until checked once hidden (see `privacy::check_hidden`), a page
                    // counts as holding typed text, so it is not put to sleep before
                    // the answer.
                    tab.typed = true;
                    (tab.id, view, want, playing)
                })
            })
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    if changes.iter().any(|(_, _, show, _)| !show) {
        arm_freeze();
    }
    for (id, view, show, playing) in changes {
        unsafe {
            if show {
                set_memory_target(&view, false);
                let _ = view.controller.SetIsVisible(true);
                privacy::run_script(&view.core, RESUME_ANIMATIONS_SCRIPT);
            } else {
                if !playing {
                    privacy::run_script(&view.core, PAUSE_MEDIA_SCRIPT);
                }
                privacy::run_script(&view.core, PAUSE_ANIMATIONS_SCRIPT);
                let _ = view.controller.SetIsVisible(false);
                set_memory_target(&view, true);
                privacy::check_hidden(&view.core, id);
            }
        }
    }
    window::repaint();
}

/// Drops the views of empty tabs: those in the background, or all of them when
/// `include_active` (typing ended without opening a page).
fn close_empty_views(include_active: bool) {
    let views = state::with(|browser| {
        let mut views = Vec::new();
        for tab in &mut browser.tabs {
            if tab.is_empty() && tab.has_view() && (include_active || !tab.active) {
                if let Some(view) = tab.live_view() {
                    views.push(view);
                }
                tab.view = ViewState::None;
                tab.shown = false;
            }
        }
        views
    })
    .unwrap_or_default();
    for view in &views {
        close_view(view);
    }
}

/// Moves keyboard focus to the active page, or to the address box for an empty tab.
fn focus_active() {
    // The link preview, while open, has the focus.
    let view = state::with(|browser| {
        let glanced = browser
            .glance
            .and_then(|id| browser.tabs.iter().find(|tab| tab.id == id));
        glanced
            .or(browser.active())
            .filter(|tab| tab.shown)
            .and_then(Tab::live_view)
    })
    .flatten();
    match view {
        Some(view) => unsafe {
            let _ = view
                .controller
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        },
        None => {
            if active_id().is_some_and(|id| !has_pending(id)) {
                toolbar::focus_address();
            }
        }
    }
}

fn has_pending(id: u64) -> bool {
    state::with(|browser| {
        browser
            .tab(id)
            .is_some_and(|tab| matches!(tab.view, ViewState::Pending(_)) && !tab.is_empty())
    })
    .unwrap_or(false)
}

/// Activates the window's focus target after Alt+Tab or a taskbar click.
pub fn restore_focus() {
    focus_active();
}

/// Opens WebView2's developer tools for the active page in their own window. Pages
/// cannot open them, and the right-click "Inspect" item stays off: only the shortcut.
fn open_dev_tools(id: Option<u64>) {
    let view = state::with(|browser| {
        let tab = match id {
            Some(id) => browser.tabs.iter().find(|tab| tab.id == id),
            None => browser.active(),
        };
        tab.and_then(|tab| tab.live_view())
    })
    .flatten();
    match view {
        Some(view) => unsafe {
            // Off for every view (privacy.rs); WebView2 opens them only while on.
            if let Ok(settings) = view.core.Settings() {
                let _ = settings.SetAreDevToolsEnabled(true);
                let _ = view.core.OpenDevToolsWindow();
                let _ = settings.SetAreDevToolsEnabled(false);
            }
        },
        None => toolbar::toast("Open a page first."),
    }
}

/// Closes a tab and, if it was active, activates its opener or the tab before it.
/// `remember` keeps its address for reopening; it is set only when the user closes the
/// tab. The user closing the last tab closes Fermata; a page closing itself never does.
fn close_tab(id: u64, remember: bool) {
    if state::with(|browser| browser.fullscreen == Some(id)).unwrap_or(false) {
        set_fullscreen(id, false);
    }
    let last = state::with(|browser| browser.tabs.len() <= 1).unwrap_or(false);
    if last {
        if remember {
            window::close();
        }
        return;
    }
    let closed = state::with(|browser| {
        let index = browser.tabs.iter().position(|tab| tab.id == id)?;
        let tab = browser.tabs.remove(index);
        privacy::forget_media(tab.id);
        let web = tab.url.starts_with("https://") || tab.url.starts_with("http://");
        if remember && web && tab.jar.is_none() {
            if browser.closed.len() == MAX_CLOSED {
                browser.closed.remove(0);
            }
            browser.closed.push((tab.url.clone(), index));
        }
        for other in &mut browser.tabs {
            if other.opener == Some(tab.id) {
                other.opener = None;
            }
        }
        let was_pip = browser.pip == Some(tab.id);
        if was_pip {
            browser.pip = None;
        }
        if browser.glance == Some(tab.id) {
            browser.glance = None;
            glance::close();
        }
        // A closed tab leaves the split; the tab beside it takes its space.
        let partner = browser
            .split
            .as_ref()
            .and_then(|split| split.sibling_of(tab.id));
        if let Some(layout) = browser.split.take() {
            browser.split = layout.without(tab.id).filter(|rest| rest.tabs().len() > 1);
        }
        browser.recent.retain(|other| *other != tab.id);
        // Next comes the split's other page, else the tab chosen before this one, else
        // the one to the left.
        let next = tab.active.then(|| {
            let (pip, glance) = (browser.pip, browser.glance);
            let before = browser.recent.iter().rev().copied().find(|other| {
                Some(*other) != pip
                    && Some(*other) != glance
                    && browser.tabs.iter().any(|tab| tab.id == *other)
            });
            partner.or(before).unwrap_or_else(|| {
                browser.tabs[index.saturating_sub(1).min(browser.tabs.len() - 1)].id
            })
        });
        let forget = browser.config.privacy.forget_closed_sites;
        // Not through the closing page: it is gone before the cookie list arrives.
        // A frozen page would hold the request until it is shown.
        let through = browser
            .tabs
            .iter()
            .filter(|tab| !tab.frozen)
            .find_map(Tab::live_view);
        Some((
            tab.live_view(),
            tab.downloads > 0,
            next,
            forget,
            through,
            partner.is_some(),
            was_pip,
        ))
    })
    .flatten();
    let Some((view, downloading, next, forget, through, unsplit, was_pip)) = closed else {
        return;
    };
    if unsplit {
        resize_views();
    }
    if forget {
        privacy::forget_unopened_sites(through.as_ref().map(|view| &view.core));
    }
    if let Some(view) = view {
        // A download the page started is followed through its view, so the view stays,
        // hidden, until the download ends (see `privacy::check_downloads`).
        if downloading {
            privacy::keep_for_downloads(id, view);
        } else {
            close_view(&view);
        }
    }
    if was_pip {
        pip::close();
    }
    match next {
        Some(next) => {
            let _ = activate(next);
        }
        None => sync_views(),
    }
}

fn activate(id: u64) -> Result<(), String> {
    // A full-screen page in picture-in-picture or a preview leaves full screen where it
    // is first, then comes (see `check_held`), so it never shows filling the tab.
    if held() == Some(id) {
        return Ok(());
    }
    let floating = state::with(|browser| {
        (browser.pip == Some(id) || browser.glance == Some(id))
            .then(|| browser.tab(id).and_then(|tab| tab.live_view()))
            .flatten()
    })
    .flatten();
    if floating.is_some_and(|view| privacy::leave_page_fullscreen(&view.core)) {
        HELD.set(Some((id, Instant::now(), false)));
        window::set_timer(window::HELD_TIMER, 50);
        return Ok(());
    }
    activate_now(id)
}

fn activate_now(id: u64) -> Result<(), String> {
    // Showing the tab in the picture-in-picture window brings it back; showing the
    // previewed one keeps it, and showing any other closes the preview.
    bring_back(id);
    match glance_tab() {
        Some(glanced) if glanced == id => keep_glance(id),
        Some(glanced) => close_tab(glanced, false),
        None => {}
    }
    let switched = state::with(|browser| {
        let index = browser.tabs.iter().position(|tab| tab.id == id)?;
        let was_active = browser.tabs[index].active;
        let now = Instant::now();
        for tab in &mut browser.tabs {
            // A tab's idle time counts from when it was left, not from when it was
            // chosen, so a tab looked at for a while is not put to sleep on leaving.
            if tab.active {
                tab.last_active = now;
            }
            tab.active = false;
        }
        let tab = &mut browser.tabs[index];
        tab.active = true;
        tab.unseen = false;
        tab.last_active = now;
        browser.recent.retain(|other| *other != id);
        browser.recent.push(id);
        Some(!was_active)
    })
    .flatten()
    .ok_or("Tab not found.")?;
    if switched {
        leave_fullscreen();
    }
    sleep_pass();
    wake_shown();
    sync_views();
    focus_active();
    Ok(())
}

/// How long searches go to the fallback engine after the configured one could not be
/// reached, before it is tried again.
const SEARCH_DOWN_FOR: Duration = Duration::from_secs(300);

thread_local! {
    /// When the configured search engine was last found unreachable.
    static SEARCH_DOWN: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// The search address to use: the configured one, or the fallback while it is down.
/// A fallback on the same service as the engine (DuckDuckGo's page without scripts,
/// with DuckDuckGo as the engine) is down with it: another service takes over.
fn fallback_for(primary: &str, fallback: String) -> String {
    let site = |template: &str| {
        Url::parse(&template.replace("%s", ""))
            .map(|url| crate::site::site_of(&url))
            .unwrap_or_default()
    };
    if site(primary) == site(&fallback) {
        customization::SECOND_FALLBACK_SEARCH_URL.to_owned()
    } else {
        fallback
    }
}

/// The search engine searches go to first, and the one taking over while it is down:
/// a self-hosted engine with the chosen one behind it, or the chosen one with
/// DuckDuckGo's page without scripts (or Startpage, see `fallback_for`) behind it.
fn search_engines() -> (String, String, bool) {
    state::with(|browser| {
        let config = &browser.config;
        let (primary, fallback) = if config.self_hosted_search {
            (
                config.self_hosted_search_url.clone(),
                config.search_url.clone(),
            )
        } else {
            let fallback = customization::DEFAULT_FALLBACK_SEARCH_URL.to_owned();
            (
                config.search_url.clone(),
                fallback_for(&config.search_url, fallback),
            )
        };
        (primary, fallback, config.privacy.fallbacks)
    })
    .unwrap_or_default()
}

fn search_template() -> String {
    let (primary, fallback, fallbacks) = search_engines();
    let down = SEARCH_DOWN
        .get()
        .is_some_and(|at| at.elapsed() < SEARCH_DOWN_FOR);
    if fallbacks && down {
        fallback
    } else {
        primary
    }
}

/// Whether the self-hosted engine's address is still to be found: it is the default,
/// or it is in use and could not be reached a moment ago (the engine moved).
pub fn self_hosted_unknown() -> bool {
    state::with(|browser| {
        let config = &browser.config;
        config.self_hosted_search_url == customization::DEFAULT_SELF_HOSTED_SEARCH_URL
            || (config.self_hosted_search
                && SEARCH_DOWN
                    .get()
                    .is_some_and(|at| at.elapsed() < SEARCH_DOWN_FOR))
    })
    .unwrap_or(false)
}

/// A SearXNG page on this PC or the home network was opened (see
/// `privacy::detect_searxng`) while the self-hosted address was still to be found: its
/// address is saved as the self-hosted one, once. The switch is left as it is.
pub fn searxng_found(page: &str) {
    let Some(address) = customization::self_hosted_from_page(page) else {
        return;
    };
    let Some(mut config) = state::with(|browser| browser.config.clone()) else {
        return;
    };
    if config.self_hosted_search_url == address || !self_hosted_unknown() {
        return;
    }
    config.self_hosted_search_url = address;
    let on = config.self_hosted_search;
    if apply_preferences(config).is_ok() && on {
        SEARCH_DOWN.set(None);
        let shown = page
            .split_once("://")
            .map_or(page, |(_, rest)| rest)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        toolbar::toast(&format!("Self-hosted search now uses {shown}"));
    }
}

/// A page could not be reached. If it was a search on the first engine and fallbacks
/// are on, the same search opens on the fallback engine, which then takes searches for
/// a few minutes.
pub fn page_unreachable(id: u64, failed: &str) {
    let (primary, fallback, fallbacks) = search_engines();
    if !fallbacks || primary == fallback {
        return;
    }
    let Some(query) = search_query(&primary, failed) else {
        return;
    };
    let Ok(target) = Url::parse(&fallback.replacen("%s", &query, 1)) else {
        return;
    };
    SEARCH_DOWN.set(Some(Instant::now()));
    // The failed search is not a page that was visited, nor a step Back goes to.
    state::with(|browser| {
        browser.history.retain(|(address, _)| address != failed);
        if let Some(tab) = browser.tab(id) {
            if tab.trail.last().map(String::as_str) == Some(failed) {
                tab.trail.pop();
            }
        }
    });
    if let Some(view) = state::with(|browser| browser.tab(id)?.live_view()).flatten() {
        // The fallback takes the failed search's place in the page's history, so Back
        // and Forward do not go to the failed one, which would fall back again.
        let replace = format!(
            "location.replace({})",
            crate::json::Value::from(target.as_str()).to_string()
        );
        let address = target.to_string();
        privacy::devtools(
            &view.core,
            "Runtime.evaluate",
            crate::json::json!({ "expression": replace, "userGesture": false }),
            move |core, reply| {
                if reply.is_none() {
                    unsafe {
                        let _ = core.Navigate(&windows::core::HSTRING::from(address.as_str()));
                    }
                }
            },
        );
    }
    let host = target
        .host_str()
        .unwrap_or("the fallback engine")
        .to_owned();
    toolbar::toast(&format!(
        "Your search engine is unreachable; searching with {host}"
    ));
}

/// The encoded query of an address made from a search template, if it is one.
fn search_query(template: &str, address: &str) -> Option<String> {
    let (before, after) = template.split_once("%s")?;
    // Compared as the engine shows addresses (a bare host gains a `/`, for one).
    let before = Url::parse(&format!("{before}x")).ok()?.to_string();
    let before = before.strip_suffix('x')?;
    let rest = address.strip_prefix(before)?;
    let end = if after.is_empty() {
        rest.find(['&', '#']).unwrap_or(rest.len())
    } else {
        rest.find(after).unwrap_or(rest.len())
    };
    Some(rest[..end].to_owned()).filter(|query| !query.is_empty())
}

fn navigate(id: u64, input: &str) -> Result<(), String> {
    let search = search_template();
    let target = normalize_input(input, &search)?;
    if target == HOME_URL {
        // An empty address empties the tab and ends its page.
        let view = state::with(|browser| {
            let tab = browser.tab(id)?;
            tab.url = HOME_URL.into();
            tab.passed.clear();
            tab.trail.clear();
            tab.ahead.clear();
            tab.title = display_title_from_url(HOME_URL);
            tab.loading = false;
            tab.shown = false;
            let view = tab.live_view();
            tab.view = ViewState::None;
            view
        })
        .flatten();
        if let Some(view) = view {
            close_view(&view);
        }
        sync_views();
        toolbar::focus_address();
        return Ok(());
    }
    let (view, has_view) = state::with(|browser| {
        let tab = browser.tab(id)?;
        if tab.is_empty() {
            // Back from the first page returns the tab to this empty state.
            tab.trail = vec![HOME_URL.into()];
        }
        tab.url = target.clone();
        tab.title = display_title_from_url(&target);
        tab.last_active = Instant::now();
        tab.loading = true;
        // A new address chosen in Fermata: what the old page went through is forgotten.
        tab.passed.clear();
        tab.scroll = None;
        tab.restore = None;
        Some((tab.live_view(), tab.has_view()))
    })
    .flatten()
    .ok_or("Tab not found.")?;
    // An empty tab that gets a page may push another tab over the live limit.
    sleep_pass();
    match view {
        Some(view) => unsafe {
            view.core
                .Navigate(&windows::core::HSTRING::from(target.as_str()))
                .map_err(|error| format!("Could not navigate: {error}"))?;
        },
        // A hidden view from typing is still being made; it loads the page when ready.
        None if has_view => {}
        None => request_view(id, None),
    }
    sync_views();
    focus_active();
    Ok(())
}

/// Puts background tabs to sleep: those over the live limit, those idle for
/// `SLEEP_AFTER`, and the oldest one while memory is low. Returns whether any slept.
fn sleep_pass() -> bool {
    let views = state::with(|browser| {
        let max_live = browser.config.performance.max_live_tabs;
        let mut candidates = browser
            .tabs
            .iter()
            .filter(|tab| can_sleep(browser, tab))
            .map(|tab| (tab.id, idle_since(tab)))
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return Vec::new();
        }
        candidates.sort_by_key(|(_, last_active)| *last_active);
        // The active tab counts even while its view is still being made, and the two
        // tabs of a split count as one.
        let split = browser.split.clone();
        let in_split = |tab: &Tab| split.as_ref().is_some_and(|split| split.has(tab.id));
        let live = |tab: &&Tab| (tab.has_view() || tab.active) && !tab.is_empty();
        // The picture-in-picture page is on screen and does not count either.
        let pip = browser.pip;
        let live_count = browser
            .tabs
            .iter()
            .filter(live)
            .filter(|tab| {
                !in_split(tab)
                    && pip != Some(tab.id)
                    && browser.glance != Some(tab.id)
                    && !tab.unseen
            })
            .count()
            + usize::from(browser.tabs.iter().filter(live).any(in_split));
        let overflow = live_count.saturating_sub(max_live);
        let pressure = memory::is_under_pressure();
        let now = Instant::now();
        let selected = candidates
            .iter()
            .enumerate()
            .filter(|(index, (_, last_active))| {
                *index < overflow.saturating_sub(WAITING_MAX)
                    || (pressure && *index == 0)
                    || now.duration_since(*last_active) >= SLEEP_AFTER
            })
            .map(|(_, (id, _))| *id)
            .collect::<Vec<_>>();
        // A split off screen sleeps as a whole, like the one tab it counts as.
        let partners = selected
            .iter()
            .filter(|id| split.as_ref().is_some_and(|split| split.has(**id)))
            .flat_map(|_| split.as_ref().map(Pane::tabs).unwrap_or_default())
            .filter(|id| candidates.iter().any(|(candidate, _)| candidate == id))
            .collect::<Vec<_>>();
        let selected = [selected, partners].concat();
        let mut views = Vec::new();
        for tab in &mut browser.tabs {
            if selected.contains(&tab.id) {
                if let Some(view) = tab.live_view() {
                    views.push((tab.id, view));
                }
                tab.view = ViewState::None;
                tab.shown = false;
                tab.loading = false;
                tab.paused = false;
            }
        }
        views
    })
    .unwrap_or_default();

    let slept = !views.is_empty();
    for (id, view) in views {
        // The page may have moved on from the address the tab last recorded.
        if let Some(url) = privacy::source(&view.core) {
            address_changed(id, &url);
        }
        sleep_view(id, view);
    }
    slept
}

thread_local! {
    /// Views of tabs gone to sleep, waiting for their page to say where its video was.
    static SLEEPING: RefCell<Vec<(u64, View)>> = const { RefCell::new(Vec::new()) };
}

/// Closes a sleeping tab's view once its page has said where its video or audio had
/// got to (kept in `media` for when it wakes, see `page_loaded`), or after two seconds
/// if it does not answer.
fn sleep_view(id: u64, view: View) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use windows::core::Interface;
    // A frozen page answers nothing.
    if let Ok(core) = view.core.cast::<ICoreWebView2_3>() {
        unsafe {
            let _ = core.Resume();
        }
    }
    let address = privacy::source(&view.core).map(|url| url.to_string());
    let core = view.core.clone();
    SLEEPING.with(|sleeping| sleeping.borrow_mut().push((id, view)));
    window::set_timer(window::SLEEP_TIMERS + id as usize, 2000);
    privacy::now_playing(&core, id, false, move |now| {
        let at = now.and_then(|now| {
            let (at, length) = (now.position?, now.duration?);
            // Not worth it near either end (or for a live stream, with no length).
            (at > 5.0 && length - at > 5.0).then_some((at, !now.playing))
        });
        if let Some(((at, paused), address)) = at.zip(address) {
            state::with(|browser| {
                if let Some(tab) = browser.tab(id).filter(|tab| !tab.has_view()) {
                    tab.media = Some((address, at, paused));
                }
            });
        }
        // Not from inside the view's own reply, which cannot close it.
        window::set_timer(window::SLEEP_TIMERS + id as usize, 1);
    });
}

/// A sleeping tab's view closes (see `sleep_view`).
pub fn slept(id: u64) {
    window::kill_timer(window::SLEEP_TIMERS + id as usize);
    let views = SLEEPING.with(|sleeping| {
        let mut sleeping = sleeping.borrow_mut();
        let (done, left) = std::mem::take(&mut *sleeping)
            .into_iter()
            .partition::<Vec<_>, _>(|(tab, _)| *tab == id);
        *sleeping = left;
        done
    });
    for (_, view) in views {
        close_view(&view);
    }
}

/// What a hidden tab's page answered (see `privacy::check_hidden`): whether it holds
/// text the user typed (such a page is never put to sleep while hidden), and where it
/// is scrolled.
pub fn hidden(id: u64, typed: bool, scroll: Option<(String, f64, f64)>) {
    let changed = state::with(|browser| {
        let tab = browser
            .tabs
            .iter_mut()
            .find(|tab| tab.id == id && !tab.shown)?;
        let changed = tab.typed != typed;
        tab.typed = typed;
        tab.scroll = scroll;
        Some(changed)
    })
    .flatten()
    .unwrap_or(false);
    if changed {
        arm_sleep_timer();
    }
}

/// A tab's page finished loading. A page woken from sleep scrolls back to where it was
/// left, and its video goes on from where it was, if it is still the same address.
pub fn page_loaded(id: u64, core: &ICoreWebView2) {
    let (restore, media) = state::with(|browser| {
        let tab = browser.tab(id)?;
        Some((tab.restore.take(), tab.media.take()))
    })
    .flatten()
    .unwrap_or_default();
    let here = privacy::source(core).map(|url| url.to_string());
    if let Some((address, x, y)) = restore {
        if here.as_deref() == Some(address.as_str()) {
            privacy::restore_scroll(core, x, y);
        }
    }
    if let Some((address, at, paused)) = media {
        if here.as_deref() == Some(address.as_str()) {
            privacy::return_media_to(core, at, paused);
        }
    }
}

/// Since when a background tab has been idle: since it was last active, or last played
/// sound if that was later.
fn idle_since(tab: &Tab) -> Instant {
    tab.heard
        .map_or(tab.last_active, |heard| heard.max(tab.last_active))
}

/// Background tabs that may sleep: not on screen, awake, with a page, not downloading,
/// not playing sound, not holding typed text, not isolated (sleeping would empty its
/// cookie jar), and not part of an open popup and its opener.
fn can_sleep(browser: &Browser, tab: &Tab) -> bool {
    !tab.active
        && !tab.unseen
        && !(tab.audible && !tab.muted)
        && tab.jar.is_none()
        && browser.pip != Some(tab.id)
        && browser.glance != Some(tab.id)
        && !browser.shown_split().is_some_and(|split| split.has(tab.id))
        && tab.has_view()
        && !tab.is_empty()
        && tab.downloads == 0
        && !tab.typed
        && tab.opener.is_none()
        && !browser
            .tabs
            .iter()
            .any(|other| other.opener == Some(tab.id))
}

/// How long until the next background tab is due to sleep, capped so memory pressure
/// is still noticed. `None` when no background tab is live, so no timer runs at all.
fn next_sleep_check() -> Option<Duration> {
    state::with(|browser| {
        let oldest = browser
            .tabs
            .iter()
            .filter(|tab| can_sleep(browser, tab))
            .map(idle_since)
            .min();
        oldest.map(|oldest| {
            (oldest + SLEEP_AFTER)
                .saturating_duration_since(Instant::now())
                .min(PRESSURE_CHECK_EVERY)
        })
    })
    .flatten()
}

fn arm_sleep_timer() {
    match next_sleep_check() {
        Some(wait) => window::set_timer(window::SLEEP_TIMER, wait.as_millis() as u32),
        None => window::kill_timer(window::SLEEP_TIMER),
    }
}

pub fn sleep_timer() {
    window::kill_timer(window::SLEEP_TIMER);
    sleep_pass();
    after_change();
}

/// The area a tab's view covers: below the toolbar (its half of it in a split), or the
/// whole window in fullscreen.
fn view_rect(id: u64) -> RECT {
    if glance_tab() == Some(id) {
        return glance::page_rect();
    }
    let (fullscreen, split) =
        state::with(|browser| (browser.fullscreen == Some(id), browser.split.clone()))
            .unwrap_or((false, None));
    if fullscreen {
        return window::client_rect();
    }
    if pip_tab() == Some(id) {
        return pip::page_rect();
    }
    split
        .and_then(|split| split::pane_of(id, &split))
        .unwrap_or_else(split::page_area)
}

/// Keeps live views sized to the window; called when the window resizes.
/// The picture-in-picture window switched between the page and the player.
pub fn player_changed() {
    resize_views();
    sync_views();
}

pub fn resize_views() {
    glance::place();
    let views = state::with(|browser| {
        browser
            .tabs
            .iter()
            .filter_map(|tab| Some((tab.id, tab.live_view()?)))
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    for (id, view) in views {
        unsafe {
            let _ = view.controller.SetBounds(view_rect(id));
        }
    }
}

/// WebView2 places its own popups (select lists, tooltips) from the window position.
pub fn window_moved() {
    glance::place();
    let views = state::with(|browser| {
        browser
            .tabs
            .iter()
            .filter_map(Tab::live_view)
            .collect::<Vec<_>>()
    })
    .unwrap_or_default();
    for view in views {
        unsafe {
            let _ = view.controller.NotifyParentWindowPositionChanged();
        }
    }
}

/// Shows a page's fullscreen element, such as a video, over the whole screen, or
/// restores the window when the page leaves fullscreen.
pub fn set_fullscreen(id: u64, on: bool) {
    // A previewed page, or the one in picture-in-picture, fills its own panel or
    // window, as neither is the active tab.
    let changed = state::with(|browser| {
        let active = browser.active().is_some_and(|tab| tab.id == id);
        let paired = browser.shown_split().is_some_and(|split| split.has(id));
        if on && (active || paired) {
            // A page of a split going fullscreen becomes the active tab.
            for tab in &mut browser.tabs {
                tab.active = tab.id == id;
            }
            browser.fullscreen = Some(id);
        } else if !on && browser.fullscreen == Some(id) {
            browser.fullscreen = None;
        } else {
            return false;
        }
        true
    })
    .unwrap_or(false);
    if !changed {
        return;
    }
    window::set_fullscreen(on);
    toolbar::set_visible(!on);
    resize_views();
    sync_views();
    toolbar::refresh();
}

/// Leaves fullscreen before another tab is shown.
fn leave_fullscreen() {
    let fullscreen = state::with(|browser| {
        let id = browser.fullscreen?;
        Some((id, browser.tab(id).and_then(|tab| tab.live_view())))
    })
    .flatten();
    if let Some((id, view)) = fullscreen {
        if let Some(view) = view {
            privacy::run_script(&view.core, "document.exitFullscreen?.()");
        }
        set_fullscreen(id, false);
    }
}

pub fn download_started(id: u64, name: &str) {
    state::with(|browser| {
        if let Some(tab) = browser.tab(id) {
            tab.downloads += 1;
        }
    });
    toolbar::toast(&format!("Downloading {name}"));
}

/// `reason`: why it failed, empty if it was cancelled.
pub fn download_finished(id: u64, name: &str, saved: bool, reason: &str) {
    state::with(|browser| {
        if let Some(tab) = browser.tab(id) {
            tab.downloads = tab.downloads.saturating_sub(1);
        }
    });
    toolbar::toast(&if saved {
        format!("Saved {name} to Downloads")
    } else if reason.is_empty() {
        format!("Download cancelled: {name}")
    } else {
        format!("Download failed ({reason}): {name}")
    });
    arm_sleep_timer();
}

pub fn page_started(id: u64) {
    state::with(|browser| {
        if let Some(tab) = browser.tab(id) {
            tab.loading = true;
            tab.frozen = false;
        }
    });
    toolbar::refresh();
}

pub fn page_finished(id: u64) {
    let found = state::with(|browser| {
        let tab = browser.tab(id)?;
        tab.loading = false;
        if tab.title.trim().is_empty() {
            tab.title = display_title_from_url(&tab.url);
        }
        if !tab.shown {
            arm_freeze();
        }
        Some(tab.live_view())
    })
    .flatten();
    if let Some(Some(view)) = found {
        privacy::run_script(&view.core, PAGE_STYLE);
    }
    toolbar::refresh();
}

pub fn title_changed(id: u64, title: &str) {
    let changed = state::with(|browser| {
        let tab = browser.tab(id)?;
        let clean = title.trim();
        let next = if clean.is_empty() {
            display_title_from_url(&tab.url)
        } else {
            clean.chars().take(80).collect()
        };
        if tab.title == next {
            return None;
        }
        tab.title = next.clone();
        let url = tab.url.clone();
        // The history entry for this page gets its real title.
        if let Some(entry) = browser
            .history
            .iter_mut()
            .rev()
            .find(|(address, _)| *address == url)
        {
            entry.1 = next;
        }
        Some(())
    })
    .flatten();
    if changed.is_some() {
        toolbar::refresh();
    }
}

/// The page's address changed: a navigation, a redirect or a script update.
pub fn address_changed(id: u64, url: &Url) {
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    state::with(|browser| {
        let title = browser.tab(id).map(|tab| {
            tab.url = url.to_string();
            step_trail(&mut tab.trail, &mut tab.ahead, url.as_str());
            tab.title.clone()
        });
        // An isolated tab's pages stay out of the history, as in a private window.
        let isolated = browser.tab(id).is_some_and(|tab| tab.jar.is_some());
        if let (Some(title), false) = (title, isolated) {
            remember_visit(browser, url.as_str(), &title);
        }
    });
    toolbar::refresh();
}

/// The most pages a tab's trail holds.
const TRAIL_LENGTH: usize = 50;

/// Follows a tab to `address`: back to the page before (the trail shortens, and the
/// page left waits ahead), forward to the page ahead, or on to a new one (nothing is
/// ahead any more).
fn step_trail(trail: &mut Vec<String>, ahead: &mut Vec<String>, address: &str) {
    if trail.len() >= 2 && trail[trail.len() - 2] == address {
        if let Some(left) = trail.pop() {
            if ahead.len() == TRAIL_LENGTH {
                ahead.remove(0);
            }
            ahead.push(left);
        }
    } else if trail.last().map(String::as_str) != Some(address) {
        if ahead.last().map(String::as_str) == Some(address) {
            ahead.pop();
        } else {
            ahead.clear();
        }
        if trail.len() == TRAIL_LENGTH {
            trail.remove(0);
        }
        trail.push(address.to_owned());
    }
}

/// Back or forward in a tab (`None`: the active one). Back goes through the engine's
/// history, then, once that ends (the tab slept and woke since), through the tab's
/// trail. `from_page` is a mouse button pressed in the page, which the engine answers
/// itself when it can: only the trail is left to Fermata then.
pub fn history_step(id: Option<u64>, forward: bool, from_page: bool) {
    let Some(id) = id.or_else(active_id) else {
        return;
    };
    let found = state::with(|browser| {
        let tab = browser.tab(id)?;
        let before = tab
            .trail
            .len()
            .checked_sub(2)
            .map(|index| tab.trail[index].clone());
        Some((tab.live_view(), before, tab.ahead.last().cloned()))
    })
    .flatten();
    let Some((view, before, next)) = found else {
        return;
    };
    let Some(view) = view else {
        // An empty tab Back emptied: Forward opens the page it left.
        if let (true, Some(next)) = (forward, next) {
            let empty = state::with(|browser| browser.tab(id).is_some_and(|tab| tab.is_empty()));
            if empty == Some(true) {
                let _ = navigate(id, &next);
            }
        }
        return;
    };
    unsafe {
        let mut can = windows::core::BOOL::default();
        if forward {
            if view.core.CanGoForward(&mut can).is_ok() && can.as_bool() {
                if !from_page {
                    let _ = view.core.GoForward();
                }
            } else if let Some(next) = next {
                let _ = view
                    .core
                    .Navigate(&windows::core::HSTRING::from(next.as_str()));
            }
            return;
        }
        if view.core.CanGoBack(&mut can).is_ok() && can.as_bool() {
            if !from_page {
                let _ = view.core.GoBack();
            }
        } else if before.as_deref() == Some(HOME_URL) {
            // Later: this can be a key pressed in the very page the view closing ends.
            window::post_action(Action::Later(Box::new(move || back_to_empty(id))));
        } else if let Some(before) = before {
            let _ = view
                .core
                .Navigate(&windows::core::HSTRING::from(before.as_str()));
        }
    }
}

/// The mouse's back button pressed on a tab's first page, which was opened in it while
/// it was empty: the tab becomes empty again.
pub fn back_to_empty(id: u64) {
    let left = state::with(|browser| {
        let tab = browser.tab(id)?;
        let first = tab.trail.len() == 2 && tab.trail[0] == HOME_URL;
        first.then(|| (tab.url.clone(), std::mem::take(&mut tab.ahead)))
    })
    .flatten();
    let Some((page, mut ahead)) = left else {
        return;
    };
    // An empty address is what empties a tab; Forward then opens the page left.
    if navigate(id, "").is_ok() {
        ahead.push(page);
        state::with(|browser| {
            if let Some(tab) = browser.tab(id) {
                tab.ahead = ahead;
            }
        });
    }
}

/// The engine's browser process crashed; every view is gone. The active page opens
/// again, which starts a new engine.
pub fn engine_lost() {
    state::with(|browser| {
        for tab in &mut browser.tabs {
            tab.view = ViewState::None;
            tab.shown = false;
            tab.loading = false;
        }
    });
    toolbar::toast("The browser engine stopped and was restarted.");
    wake_shown();
    after_change();
}

/// Starts the engine again with new browser arguments (software rendering), reopening
/// the active page.
fn restart_engine() {
    if !engine::is_running() {
        return;
    }
    let views = state::with(|browser| {
        let mut views = Vec::new();
        for tab in &mut browser.tabs {
            if let Some(view) = tab.live_view() {
                views.push((tab.id, view));
            }
            tab.view = ViewState::None;
            tab.shown = false;
            tab.loading = false;
        }
        views
    })
    .unwrap_or_default();
    for (id, view) in &views {
        if let Some(url) = privacy::source(&view.core) {
            address_changed(*id, &url);
        }
        close_view(view);
    }
    engine::stop_now();
    crate::ublock::engine_restarted();
    wake_shown();
}

/// Saves changed settings and applies them to live tabs and the toolbar.
fn apply_preferences(config: CustomizationConfig) -> Result<(), String> {
    let config_dir = state::with(|browser| browser.config_dir.clone()).unwrap_or_default();
    let saved = customization::save(&config_dir, config)?;
    let (views, trackers_changed, restart, javascript_changed, menu_changed, theme_changed) =
        state::with(|browser| {
            let old = &browser.config;
            let blocking_changed =
                browser.blocking() != saved.privacy.aggressive_ad_tracker_blocking;
            let trackers_changed = old.privacy.block_trackers != saved.privacy.block_trackers;
            // These are read when the engine starts (see profile.rs), so it restarts.
            let restart = old.performance.software_rendering
                != saved.performance.software_rendering
                || old.webpage.drm != saved.webpage.drm
                || old.privacy.encrypted_dns != saved.privacy.encrypted_dns
                || old.privacy.proxy_auto_detect != saved.privacy.proxy_auto_detect
                || (saved.privacy.encrypted_dns
                    && old.privacy.fallbacks != saved.privacy.fallbacks)
                || blocking_changed
                // The cookie block is read at start; the banner script and Lite's list
                // are set up with each view.
                || trackers_changed
                || old.privacy.hide_cookie_banners != saved.privacy.hide_cookie_banners
                || old.webpage.extensions_off != saved.webpage.extensions_off
                // Engine overrides stay for a view's life, so views start again.
                || old.privacy.resist_fingerprinting != saved.privacy.resist_fingerprinting;
            let javascript_changed = old.webpage.javascript != saved.webpage.javascript;
            let menu_changed = old.webpage.context_menu != saved.webpage.context_menu;
            let theme_changed = old.theme != saved.theme;
            browser.set_config(saved.clone());
            let views = browser
                .tabs
                .iter()
                .filter_map(Tab::live_view)
                .collect::<Vec<_>>();
            (
                views,
                trackers_changed,
                restart,
                javascript_changed,
                menu_changed,
                theme_changed,
            )
        })
        .ok_or("Browser state is unavailable.")?;
    if theme_changed {
        toolbar::theme_changed();
    }
    window::hide_from_capture(saved.privacy.hide_from_capture);
    for view in &views {
        if trackers_changed {
            privacy::apply_optional_protections(&view.core, saved.privacy.block_trackers);
        }
        if theme_changed {
            privacy::set_color_scheme(&view.core);
        }
        if menu_changed {
            unsafe {
                if let Ok(settings) = view.core.Settings() {
                    let _ = settings.SetAreDefaultContextMenusEnabled(saved.webpage.context_menu);
                }
            }
        }
        if javascript_changed && !restart {
            unsafe {
                if let Ok(settings) = view.core.Settings() {
                    let _ = settings.SetIsScriptEnabled(saved.webpage.javascript);
                }
                let _ = view.core.Reload();
            }
        }
    }
    if restart {
        restart_engine();
    }
    // Blocking turned on before uBlock Origin Lite is here: the engine starts again
    // with it once it is downloaded.
    if saved.privacy.aggressive_ad_tracker_blocking {
        crate::ublock::ensure();
    }
    Ok(())
}

/// Closing the window: the kept sign-ins are saved (see `keep`), every view closes, the
/// engine exits, then the window goes. The profile folder is deleted after the message
/// loop ends (see `main`).
pub fn shutdown() {
    let first = state::with(|browser| {
        if browser.closing {
            return None;
        }
        browser.closing = true;
        let kept = !browser.config.privacy.keep_signed_in.is_empty();
        Some(
            browser
                .tabs
                .iter()
                .filter(|tab| kept && tab.jar.is_none())
                .find_map(|tab| Some((tab.id, tab.live_view()?))),
        )
    })
    .flatten();
    let Some(saving) = first else {
        return;
    };
    window::hide();
    // Never wait forever on the engine.
    window::set_timer(window::QUIT_TIMER, 5000);
    match saving {
        Some((id, view)) => crate::keep::save(&view.core, id, close_everything),
        None => close_everything(),
    }
}

fn close_everything() {
    let views = state::with(|browser| {
        let mut views = Vec::new();
        for tab in &mut browser.tabs {
            if let Some(view) = tab.live_view() {
                views.push(view);
            }
            tab.view = ViewState::None;
        }
        views
    })
    .unwrap_or_default();
    pip::close();
    glance::close();
    for view in &views {
        close_view(view);
    }
    engine::shutdown(Box::new(window::destroy));
}

/// Reduced motion for pages: transitions are off and animations end at once. Transitions
/// are turned off (0s) rather than made very short: a short one on every element would
/// make each element without a transition of its own (transition-property defaults to
/// `all`) animate every change, so a zoom or a page-wide change started thousands of
/// transitions (zooming YouTube took 0.5 to 0.9 s instead of about 0.1 s).
///
/// The colour scheme is not forced on pages: sites are only told the preferred one (see
/// `privacy::set_color_scheme`), since forcing it turned the default text white on sites
/// that paint their own light background.
const PAGE_STYLE: &str = r#"(() => {
  if (document.getElementById('__fermata_safe_page_style')) return;
  const style = document.createElement('style');
  style.id = '__fermata_safe_page_style';
  style.textContent = '*,*::before,*::after{animation-duration:.001ms!important;animation-iteration-count:1!important;scroll-behavior:auto!important;transition-duration:0s!important;transition-delay:0s!important}';
  document.documentElement.append(style);
})();"#;

/// Links that ask for a new window (middle-click, Ctrl+click, target=_blank) become
/// a sleeping tab: only the URL is stored, so nothing loads until it is opened.
pub fn queue_sleeping_tab(url: Url, from: Option<u64>, load: bool) {
    if !matches!(url.scheme(), "http" | "https") {
        return;
    }
    let id = state::with(|browser| {
        let id = browser.next_id;
        browser.next_id += 1;
        let url = url.to_string();
        let title = display_title_from_url(&url);
        let mut tab = Tab::new(id, url, title, false);
        tab.jar = jar_of(browser, from);
        tab.unseen = load;
        browser.tabs.push(tab);
        id
    });
    // A link opened in a new tab loads now, so it is ready when it is looked at.
    if let (true, Some(id)) = (load, id) {
        request_view(id, None);
    }
    toolbar::refresh();
}

/// Tabs only show web pages (and the blank page WebView2 starts popups with).
pub fn is_allowed_navigation(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        || url.as_str() == "about:blank"
        || crate::extensions::is_own_page(url)
}

/// Query parameters that only tie a click to an ad, campaign or profile.
const TRACKING_PARAMETERS: &str = concat!(
    "fbclid\n",
    "gclid\n",
    "dclid\n",
    "gbraid\n",
    "wbraid\n",
    "msclkid\n",
    "yclid\n",
    "twclid\n",
    "ttclid\n",
    "igshid\n",
    "mc_cid\n",
    "mc_eid\n",
    "_hsenc\n",
    "_hsmi\n",
    "mkt_tok\n",
    "li_fat_id\n",
    "oly_anon_id\n",
    "oly_enc_id\n",
    "vero_id\n",
    "rb_clickid\n",
    "s_cid\n",
    "srsltid\n",
    "_ga\n",
    "_gl\n",
);

/// The address without tracking parameters (any `utm_*` and the list above), or `None`
/// when it has none.
pub fn without_tracking(url: &Url) -> Option<Url> {
    let tracking = |name: &str| {
        let name = name.to_ascii_lowercase();
        name.starts_with("utm_") || TRACKING_PARAMETERS.lines().any(|tracking| tracking == name)
    };
    url.query_pairs().any(|(name, _)| tracking(&name)).then(|| {
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(name, _)| !tracking(name))
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect();
        let mut clean = url.clone();
        if kept.is_empty() {
            clean.set_query(None);
        } else {
            clean.query_pairs_mut().clear().extend_pairs(kept);
        }
        clean
    })
}

/// The HTTPS address to try first for a plain-HTTP page, or `None` for HTTPS pages,
/// home-network hosts and addresses with their own port.
pub fn https_upgrade(url: &Url) -> Option<Url> {
    let host = url.host_str()?;
    if url.scheme() != "http" || url.port().is_some() || is_local_host(host) {
        return None;
    }
    let mut upgraded = url.clone();
    upgraded.set_scheme("https").ok()?;
    Some(upgraded)
}

/// Private, loopback and link-local addresses (IPv4 and IPv6) and `.local` names are
/// home-network hosts, which rarely serve HTTPS, so they open over plain HTTP.
pub(crate) fn is_local_host(value: &str) -> bool {
    let host = value.split(['/', '?', '#']).next().unwrap_or_default();
    // An IPv6 address comes in brackets (`[::1]:8080`): its own colons are not a port.
    // Read by the URL parser's own IPv6 reader, which the exe has anyway.
    if host.starts_with('[') {
        let bracketed = host.split_inclusive(']').next().unwrap_or_default();
        return matches!(
            url::Host::parse(bracketed),
            Ok(url::Host::Ipv6(ip))
                if ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        );
    }
    let host = host.rsplit_once(':').map_or(host, |(name, _)| name);
    host == "localhost"
        || host.ends_with(".local")
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|ip| ip.is_private() || ip.is_loopback() || ip.is_link_local())
}

pub fn normalize_input(input: &str, search_template: &str) -> Result<String, String> {
    let value = input.trim();
    if value.is_empty() {
        return Ok(HOME_URL.into());
    }
    let ascii = ascii_host(value);
    let value = ascii.as_deref().unwrap_or(value);
    // `host:port` (e.g. `localhost:8080`) also parses as a URL with scheme `host`.
    let host_with_port = value.split_once(':').is_some_and(|(_, rest)| {
        let port = rest.split('/').next().unwrap_or_default();
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
    });
    if let Ok(parsed) = Url::parse(value) {
        if matches!(parsed.scheme(), "http" | "https") {
            return Ok(parsed.to_string());
        }
        if !host_with_port {
            return Err("Fermata only opens HTTP and HTTPS addresses.".into());
        }
    }

    let is_host = !value.chars().any(char::is_whitespace)
        && (value.contains('.') || value.starts_with("localhost") || value.starts_with('['));
    if is_host {
        // Plain HTTP here, but it is never sent: the page loads over HTTPS first (see
        // `privacy::upgrade`), and falls back to HTTP, or with strict HTTPS is refused,
        // only if the site has no HTTPS. Home-network hosts stay on HTTP.
        return Url::parse(&format!("http://{value}"))
            .map(|url| url.to_string())
            .map_err(|_| "That address is not valid.".to_string());
    }

    let query: String = url::form_urlencoded::byte_serialize(value.as_bytes()).collect();
    Url::parse(&search_template.replacen("%s", &query, 1))
        .map(|url| url.to_string())
        .map_err(|_| "The configured search address is not valid.".into())
}

/// A typed address with a non-ASCII domain (`münchen.de`) in its punycode form
/// (`xn--mnchen-3ya.de`), which is how the engine names it too. The URL parser only
/// takes ASCII domains: the full international domain support would add about 120 KB
/// of Unicode tables to the exe. Text with spaces or without a dot is a search.
fn ascii_host(value: &str) -> Option<String> {
    if value.is_ascii() || value.chars().any(char::is_whitespace) {
        return None;
    }
    let (scheme, rest) = match value.find("://") {
        Some(at) => value.split_at(at + 3),
        None => ("", value),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, tail) = rest.split_at(end);
    if host.is_ascii() || !host.contains('.') {
        return None;
    }
    let labels = host
        .to_lowercase()
        .split('.')
        .map(|label| {
            if label.is_ascii() {
                Some(label.to_owned())
            } else {
                idna::punycode::encode_str(label).map(|code| format!("xn--{code}"))
            }
        })
        .collect::<Option<Vec<_>>>()?;
    Some(format!("{scheme}{}{tail}", labels.join(".")))
}

fn display_title_from_url(value: &str) -> String {
    if value == HOME_URL {
        return "New tab".into();
    }
    Url::parse(value)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "New tab".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trail_follows_back_and_new_pages() {
        let (mut trail, mut ahead) = (Vec::new(), Vec::new());
        for address in ["a", "b", "b", "c"] {
            step_trail(&mut trail, &mut ahead, address);
        }
        assert_eq!(trail, ["a", "b", "c"]);
        // Back twice, then forward once: c still waits ahead.
        step_trail(&mut trail, &mut ahead, "b");
        step_trail(&mut trail, &mut ahead, "a");
        assert_eq!(trail, ["a"]);
        assert_eq!(ahead, ["c", "b"]);
        step_trail(&mut trail, &mut ahead, "b");
        assert_eq!(trail, ["a", "b"]);
        assert_eq!(ahead, ["c"]);
        // A new page from there: nothing is ahead any more.
        step_trail(&mut trail, &mut ahead, "d");
        assert_eq!(trail, ["a", "b", "d"]);
        assert!(ahead.is_empty());
        for index in 0..TRAIL_LENGTH + 5 {
            step_trail(&mut trail, &mut ahead, &index.to_string());
        }
        assert_eq!(trail.len(), TRAIL_LENGTH);
    }

    #[test]
    fn search_queries_are_found_in_search_addresses() {
        let template = "http://localhost:8080/search?q=%s";
        let typed = normalize_input("rust borrow checker", template).unwrap();
        assert_eq!(
            super::search_query(template, &typed).as_deref(),
            Some("rust+borrow+checker")
        );
        assert_eq!(
            super::search_query(template, "http://localhost:8080/search?q=a&page=2").as_deref(),
            Some("a")
        );
        assert_eq!(
            super::search_query(template, "https://example.com/?q=a"),
            None
        );
        assert_eq!(
            super::search_query(
                "https://s.example/%s/results",
                "https://s.example/cats/results"
            )
            .as_deref(),
            Some("cats")
        );
    }

    use crate::customization::DEFAULT_SEARCH_URL as SEARCH;

    #[test]
    fn international_domains_become_punycode() {
        assert_eq!(
            normalize_input("münchen.de/straße?q=1", SEARCH).unwrap(),
            "http://xn--mnchen-3ya.de/stra%C3%9Fe?q=1"
        );
        assert_eq!(
            normalize_input("https://Ñandú.es", SEARCH).unwrap(),
            "https://xn--and-6ma2c.es/"
        );
        // Searches stay searches.
        assert!(normalize_input("café", SEARCH)
            .unwrap()
            .contains("q=caf%C3%A9"));
        assert!(normalize_input("qué es esto.", SEARCH)
            .unwrap()
            .contains("q=qu%C3%A9+es+esto."));
    }

    #[test]
    fn plain_http_pages_are_tried_over_https_first() {
        let upgrade = |input: &str| https_upgrade(&Url::parse(input).unwrap()).map(String::from);
        assert_eq!(
            upgrade("http://neverssl.com/a?b=1"),
            Some("https://neverssl.com/a?b=1".into())
        );
        assert_eq!(upgrade("https://example.com/"), None);
        assert_eq!(upgrade("http://localhost:8080/search?q=a"), None);
        assert_eq!(upgrade("http://192.168.1.1/"), None);
        assert_eq!(upgrade("http://example.com:8000/"), None);
        assert_eq!(upgrade("http://[::1]/"), None);
        assert_eq!(upgrade("http://[fd12:3456::1]/"), None);
        assert_eq!(upgrade("http://[fe80::1]/"), None);
        assert_eq!(upgrade("http://169.254.1.1/"), None);
        // Public IPv6 still goes over HTTPS first.
        assert_eq!(
            upgrade("http://[2001:db8::1]/"),
            Some("https://[2001:db8::1]/".into())
        );
    }

    #[test]
    fn an_old_webview2_is_named_as_the_cause() {
        use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOINTERFACE};
        let old = view_error("secure", &E_NOINTERFACE.into());
        assert!(old.starts_with("WebView2 is too old"), "{old}");
        let other = view_error("create", &E_ACCESSDENIED.into());
        assert!(
            other.starts_with("Could not create the tab view: "),
            "{other}"
        );
    }

    #[test]
    fn local_hosts_cover_ipv6_and_link_local() {
        for local in [
            "localhost",
            "nas.local",
            "192.168.1.50:8080",
            "10.0.0.2/admin",
            "127.0.0.1",
            "169.254.10.20",
            "[::1]",
            "[::1]:8080",
            "[fd00::5]:3000/path",
            "[fe80::1]",
        ] {
            assert!(is_local_host(local), "{local}");
        }
        for public in [
            "example.com",
            "8.8.8.8",
            "[2001:db8::1]",
            "[2606:4700::1111]:443",
            "[::ffff:8.8.8.8]",
            "[not an address]",
            "[",
        ] {
            assert!(!is_local_host(public), "{public}");
        }
    }

    #[test]
    fn tracking_parameters_are_dropped_and_others_kept() {
        let clean = |input: &str| without_tracking(&Url::parse(input).unwrap()).map(String::from);
        assert_eq!(
            clean("https://shop.example/item?id=7&utm_source=mail&fbclid=abc&color=red"),
            Some("https://shop.example/item?id=7&color=red".into())
        );
        assert_eq!(
            clean("https://example.com/?UTM_Campaign=x#top"),
            Some("https://example.com/#top".into())
        );
        assert_eq!(clean("https://example.com/search?q=utm_source"), None);
        assert_eq!(clean("https://example.com/"), None);
    }

    #[test]
    fn searches_plain_language_with_the_configured_engine() {
        let url = normalize_input("quiet private browser", SEARCH).unwrap();
        assert_eq!(url, "https://duckduckgo.com/?q=quiet+private+browser");
        let url = normalize_input("a&b", "https://lite.duckduckgo.com/lite/?q=%s").unwrap();
        assert_eq!(url, "https://lite.duckduckgo.com/lite/?q=a%26b");
    }

    #[test]
    fn a_fallback_on_the_engine_s_own_service_is_replaced() {
        let duckduckgo = customization::DEFAULT_SEARCH_URL;
        let html = customization::DEFAULT_FALLBACK_SEARCH_URL.to_owned();
        assert_eq!(
            fallback_for(duckduckgo, html.clone()),
            customization::SECOND_FALLBACK_SEARCH_URL
        );
        assert_eq!(
            fallback_for("http://localhost:8080/search?q=%s", html.clone()),
            html
        );
    }

    #[test]
    fn only_web_links_are_opened_for_other_apps() {
        assert_eq!(
            web_link(" https://example.com/a?b=1 ").as_deref(),
            Some("https://example.com/a?b=1")
        );
        assert_eq!(
            web_link("http://example.com").as_deref(),
            Some("http://example.com/")
        );
        for refused in [
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "--flag",
            "example.com",
        ] {
            assert_eq!(web_link(refused), None, "{refused}");
        }
    }

    #[test]
    fn typed_hostnames_go_through_https_first() {
        // Typed without a scheme, a host gets the one the HTTPS-first upgrade starts
        // from; home-network hosts are left on plain HTTP.
        let typed = normalize_input("example.com", SEARCH).unwrap();
        assert_eq!(typed, "http://example.com/");
        assert_eq!(
            https_upgrade(&Url::parse(&typed).unwrap()).map(String::from),
            Some("https://example.com/".into())
        );
        let home = normalize_input("nas.local", SEARCH).unwrap();
        assert_eq!(https_upgrade(&Url::parse(&home).unwrap()), None);
    }

    #[test]
    fn home_network_hosts_use_http() {
        for (input, expected) in [
            ("192.168.1.50:8080", "http://192.168.1.50:8080/"),
            ("10.0.0.2/admin", "http://10.0.0.2/admin"),
            ("nas.local", "http://nas.local/"),
            ("localhost:8080", "http://localhost:8080/"),
            ("8.8.8.8", "http://8.8.8.8/"),
            ("[::1]:8080", "http://[::1]:8080/"),
            ("[fd00::5]/admin", "http://[fd00::5]/admin"),
        ] {
            assert_eq!(normalize_input(input, SEARCH).unwrap(), expected);
        }
    }

    #[test]
    fn tabs_only_navigate_to_web_pages() {
        for url in [
            "https://example.com/",
            "http://localhost:8080/search?q=a",
            "about:blank",
        ] {
            assert!(is_allowed_navigation(&Url::parse(url).unwrap()), "{url}");
        }
        for url in [
            "file:///C:/secret.txt",
            "javascript:alert(1)",
            "data:text/html,hi",
            "about:settings",
            "edge://settings",
        ] {
            assert!(!is_allowed_navigation(&Url::parse(url).unwrap()), "{url}");
        }
    }

    #[test]
    fn empty_input_empties_the_tab() {
        assert_eq!(normalize_input("   ", SEARCH).unwrap(), HOME_URL);
        assert_eq!(display_title_from_url(HOME_URL), "New tab");
    }

    #[test]
    fn rejects_dangerous_schemes() {
        assert!(normalize_input("file:///C:/secret.txt", SEARCH).is_err());
        assert!(normalize_input("javascript:alert(1)", SEARCH).is_err());
    }

    #[test]
    fn page_style_has_no_home_page_handling() {
        assert!(!PAGE_STYLE.contains("colorScheme"));
        assert!(!PAGE_STYLE.contains("home.html"));
    }
}
