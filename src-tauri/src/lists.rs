//! The lists that open under the address box: this session's history (`Ctrl+H`), the
//! bookmarks (`Ctrl+B`) and this session's downloads (`Ctrl+J`). Typing filters the
//! list, the arrow keys move the mark, and `Enter` or a click opens the marked entry;
//! `Shift+Delete` removes it from the list. A download opens as a file; `Shift+Enter`
//! or a right-click shows it in its folder instead. History and downloads are kept
//! only in memory.
//!
//! While an address is typed, the same list suggests pages (see `suggest`).

use crate::browser::{self, Action};
use crate::{bookmarks, panel, state, toolbar};
use std::cell::RefCell;
use url::Url;
use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub use panel::Kind;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Saving,
    Saved,
    Failed,
}

struct Download {
    path: String,
    name: String,
    progress: Progress,
}

/// What the list shows: its kind, the filter typed, each row's key (an address, or a
/// file's path) and the marked row.
struct View {
    kind: Kind,
    filter: String,
    keys: Vec<String>,
    marked: usize,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    /// This session's downloads, oldest first.
    static DOWNLOADS: RefCell<Vec<Download>> = const { RefCell::new(Vec::new()) };
}

const MAX_DOWNLOADS: usize = 200;

pub fn download_started(path: &str, name: &str) {
    DOWNLOADS.with(|list| {
        let mut list = list.borrow_mut();
        list.retain(|download| download.path != path);
        if list.len() == MAX_DOWNLOADS {
            list.remove(0);
        }
        list.push(Download {
            path: path.to_owned(),
            name: name.to_owned(),
            progress: Progress::Saving,
        });
    });
    refresh(Kind::Downloads);
}

pub fn download_finished(path: &str, saved: bool) {
    DOWNLOADS.with(|list| {
        if let Some(download) = list
            .borrow_mut()
            .iter_mut()
            .find(|download| download.path == path)
        {
            download.progress = if saved {
                Progress::Saved
            } else {
                Progress::Failed
            };
        }
    });
    refresh(Kind::Downloads);
}

/// The site, for the end of a row.
fn site(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|url| {
            url.host_str()
                .map(|host| host.trim_start_matches("www.").to_owned())
        })
        .unwrap_or_default()
}

fn row(title: &str, detail: String) -> panel::Row {
    panel::Row {
        title: title.to_owned(),
        detail,
        dot: None,
    }
}

/// Pages (address, title) matching `filter`, newest first.
fn pages<'a>(
    pages: impl DoubleEndedIterator<Item = &'a (String, String)>,
    filter: &str,
) -> (Vec<String>, Vec<panel::Row>) {
    pages
        .rev()
        .filter(|(url, title)| {
            filter.is_empty()
                || url.to_lowercase().contains(filter)
                || title.to_lowercase().contains(filter)
        })
        .map(|(url, title)| {
            let title = if title.is_empty() { url } else { title };
            (url.clone(), row(title, site(url)))
        })
        .unzip()
}

/// Shows the list of `kind` matching `filter` (in the title, address or file name).
pub fn filter(kind: Kind, filter: &str) {
    let filter = filter.trim().to_lowercase();
    let (keys, rows) = match kind {
        Kind::History => {
            state::with(|browser| pages(browser.history.iter(), &filter)).unwrap_or_default()
        }
        Kind::Bookmarks => pages(bookmarks::all().iter(), &filter),
        Kind::Downloads => DOWNLOADS.with(|list| {
            list.borrow()
                .iter()
                .rev()
                .filter(|download| {
                    filter.is_empty() || download.name.to_lowercase().contains(&filter)
                })
                .map(|download| {
                    let detail = match download.progress {
                        Progress::Saving => "Saving\u{2026}",
                        Progress::Saved => "Saved",
                        Progress::Failed => "Failed",
                    };
                    (
                        download.path.clone(),
                        row(&download.name, detail.to_owned()),
                    )
                })
                .unzip()
        }),
        Kind::Tabs | Kind::Suggestions => return,
    };
    let marked = VIEW.with(|view| {
        let previous = view
            .borrow()
            .as_ref()
            .filter(|view| view.kind == kind && view.filter == filter)
            .map_or(0, |view| view.marked);
        let marked = previous.min(keys.len().saturating_sub(1));
        *view.borrow_mut() = Some(View {
            kind,
            filter,
            keys,
            marked,
        });
        marked
    });
    panel::show(kind, rows, marked);
}

/// Shows the list again if it shows `kind`, after its entries changed.
fn refresh(kind: Kind) {
    let shown = VIEW.with(|view| {
        view.borrow()
            .as_ref()
            .filter(|view| view.kind == kind)
            .map(|view| view.filter.clone())
    });
    if let Some(text) = shown {
        filter(kind, &text);
    }
}

/// Marks the next or previous entry. Among suggestions, Up from the first one marks
/// none again, so Enter opens what was typed.
pub fn move_mark(step: isize) {
    let marked = VIEW.with(|view| {
        let mut view = view.borrow_mut();
        let view = view.as_mut()?;
        let count = view.keys.len() as isize;
        if count == 0 {
            return None;
        }
        view.marked = match (view.kind, view.marked) {
            (Kind::Suggestions, panel::NO_HIGHLIGHT) if step > 0 => 0,
            (Kind::Suggestions, panel::NO_HIGHLIGHT) => panel::NO_HIGHLIGHT,
            (Kind::Suggestions, 0) if step < 0 => panel::NO_HIGHLIGHT,
            (_, marked) => (marked as isize + step).clamp(0, count - 1) as usize,
        };
        Some(view.marked)
    });
    if let Some(marked) = marked {
        panel::set_highlight(marked);
    }
}

fn marked() -> Option<(Kind, String)> {
    VIEW.with(|view| {
        let view = view.borrow();
        let view = view.as_ref()?;
        Some((view.kind, view.keys.get(view.marked)?.clone()))
    })
}

/// Opens the marked entry; `folder`: a download shows in its folder instead. Returns
/// whether the list should close (it stays open for a download still saving).
pub fn open(folder: bool) -> bool {
    let Some((kind, key)) = marked() else {
        return true;
    };
    if kind == Kind::Suggestions {
        close();
        browser::run(Action::Navigate(key));
        return true;
    }
    if kind != Kind::Downloads {
        close();
        browser::run(Action::OpenHistory(key));
        return true;
    }
    let progress = DOWNLOADS.with(|list| {
        list.borrow()
            .iter()
            .find(|download| download.path == key)
            .map(|download| download.progress)
    });
    let opened = unsafe {
        if folder {
            ShellExecuteW(
                None,
                w!("open"),
                w!("explorer.exe"),
                &HSTRING::from(format!("/select,\"{key}\"")),
                None,
                SW_SHOWNORMAL,
            )
        } else if progress == Some(Progress::Saved) {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(key.as_str()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        } else {
            toolbar::toast(if progress == Some(Progress::Failed) {
                "That download failed."
            } else {
                "That download is still saving."
            });
            return false;
        }
    };
    // ShellExecute reports success with a value above 32.
    if opened.0 as isize <= 32 {
        toolbar::toast("Could not open that file; it may have been moved or deleted.");
        return false;
    }
    close();
    true
}

/// Removes the marked entry from its list (a bookmark is deleted; a download's file is
/// left where it is).
pub fn remove() {
    let Some((kind, key)) = marked() else {
        return;
    };
    match kind {
        Kind::History => {
            state::with(|browser| browser.history.retain(|(url, _)| *url != key));
        }
        Kind::Bookmarks => {
            if let Err(error) = bookmarks::remove(&key) {
                toolbar::toast(&error);
            }
        }
        Kind::Downloads => {
            DOWNLOADS.with(|list| list.borrow_mut().retain(|download| download.path != key));
        }
        Kind::Tabs | Kind::Suggestions => return,
    }
    refresh(kind);
}

/// A click on a row; `right`: a right-click (a download shows in its folder).
pub fn clicked(kind: Kind, row: usize, right: bool) {
    VIEW.with(|view| {
        if let Some(view) = view.borrow_mut().as_mut().filter(|view| view.kind == kind) {
            view.marked = row;
        }
    });
    if right && kind != Kind::Downloads {
        return;
    }
    if open(right) && kind != Kind::Suggestions {
        toolbar::leave_list();
    }
}

/// The most suggestions shown.
const MAX_SUGGESTIONS: usize = 6;

/// How well a page matches what was typed: its site starts with it, a word of its
/// title does, or its address or title only contains it. `None`: no match.
fn suggestion_rank(typed: &str, url: &str, title: &str) -> Option<u8> {
    let url = url.to_lowercase();
    let title = title.to_lowercase();
    let bare = url
        .split_once("://")
        .map_or(url.as_str(), |(_, rest)| rest)
        .trim_start_matches("www.");
    if bare.starts_with(typed) {
        Some(0)
    } else if title.split_whitespace().any(|word| word.starts_with(typed)) {
        Some(1)
    } else if url.contains(typed) || title.contains(typed) {
        Some(2)
    } else {
        None
    }
}

/// Suggests pages for the typed address: this session's pages (newest first) and the
/// bookmarks, best matches first. Nothing is marked; nothing matching hides the list.
pub fn suggest(text: &str) {
    let typed = text.trim().to_lowercase();
    if typed.is_empty() {
        return close_suggestions();
    }
    let mut found: Vec<(u8, String, String)> = Vec::new();
    let history = state::with(|browser| browser.history.clone()).unwrap_or_default();
    let bookmarks = bookmarks::all();
    for (url, title) in history.iter().rev().chain(bookmarks.iter()) {
        if found.iter().any(|(_, known, _)| known == url) {
            continue;
        }
        if let Some(rank) = suggestion_rank(&typed, url, title) {
            found.push((rank, url.clone(), title.clone()));
        }
    }
    // A stable sort keeps the newest first within a rank.
    found.sort_by_key(|(rank, _, _)| *rank);
    found.truncate(MAX_SUGGESTIONS);
    if found.is_empty() {
        return close_suggestions();
    }
    let (keys, rows): (Vec<String>, Vec<panel::Row>) = found
        .into_iter()
        .map(|(_, url, title)| {
            let shown = if title.is_empty() { &url } else { &title };
            let detail = site(&url);
            let row = row(shown, detail);
            (url, row)
        })
        .unzip();
    VIEW.with(|view| {
        *view.borrow_mut() = Some(View {
            kind: Kind::Suggestions,
            filter: typed,
            keys,
            marked: panel::NO_HIGHLIGHT,
        });
    });
    panel::show(Kind::Suggestions, rows, panel::NO_HIGHLIGHT);
}

/// The suggestion marked with the arrow keys, if any.
pub fn marked_suggestion() -> Option<String> {
    marked()
        .filter(|(kind, _)| *kind == Kind::Suggestions)
        .map(|(_, url)| url)
}

/// Whether suggestions are shown (the arrow keys move through them).
pub fn suggesting() -> bool {
    VIEW.with(|view| {
        view.borrow()
            .as_ref()
            .is_some_and(|view| view.kind == Kind::Suggestions)
    })
}

pub fn close_suggestions() {
    if suggesting() {
        close();
    }
}

pub fn close() {
    if let Some(view) = VIEW.with(|view| view.borrow_mut().take()) {
        panel::hide(view.kind);
    }
}

#[cfg(test)]
mod tests {
    use super::suggestion_rank;

    #[test]
    fn suggestions_rank_sites_first() {
        assert_eq!(
            suggestion_rank("git", "https://github.com/", "GitHub"),
            Some(0)
        );
        assert_eq!(
            suggestion_rank("news", "https://bbc.co.uk/", "BBC News"),
            Some(1)
        );
        assert_eq!(
            suggestion_rank("hub", "https://github.com/", "GitHub"),
            Some(2)
        );
        assert_eq!(
            suggestion_rank("gitlab", "https://github.com/", "GitHub"),
            None
        );
    }
}
