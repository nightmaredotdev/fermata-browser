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
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO,
};

pub use panel::Kind;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// Bytes received, and the size if the server told it (0 otherwise).
    Saving(i64, i64),
    Saved,
    /// Why, in a few words; empty: cancelled.
    Failed(&'static str),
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
            progress: Progress::Saving(0, 0),
        });
    });
    refresh(Kind::Downloads);
}

/// More of a download arrived; the list shows it if the percentage (or, without a
/// size, the tenth of a megabyte) changed.
pub fn download_progress(path: &str, received: i64, total: i64) {
    let step = |received: i64, total: i64| {
        if total > 0 {
            received * 100 / total
        } else {
            received / 100_000
        }
    };
    let moved = DOWNLOADS.with(|list| {
        let mut list = list.borrow_mut();
        let download = list.iter_mut().find(|download| download.path == path)?;
        let Progress::Saving(before, _) = download.progress else {
            return None;
        };
        download.progress = Progress::Saving(received, total);
        Some(step(before, total) != step(received, total))
    });
    if moved == Some(true) {
        refresh(Kind::Downloads);
    }
}

/// `reason`: why it failed, empty if it was cancelled; `saved_as`: where it is now
/// (another name if a file took its name meanwhile).
pub fn download_finished(path: &str, saved: bool, reason: &'static str, saved_as: &str) {
    DOWNLOADS.with(|list| {
        if let Some(download) = list
            .borrow_mut()
            .iter_mut()
            .find(|download| download.path == path)
        {
            download.progress = if saved {
                Progress::Saved
            } else {
                Progress::Failed(reason)
            };
            if saved && saved_as != path {
                download.path = saved_as.to_owned();
                download.name = std::path::Path::new(saved_as)
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            }
        }
    });
    refresh(Kind::Downloads);
}

/// A download's state, for the end of its row: "45% of 120.3 MB", "Saved", ...
fn progress_text(progress: Progress) -> String {
    match progress {
        Progress::Saving(received, total) if total > 0 => format!(
            "{}% of {}",
            received.clamp(0, total) * 100 / total,
            crate::privacy::size_text(total).unwrap_or_default()
        ),
        Progress::Saving(received, _) => match crate::privacy::size_text(received) {
            Some(size) => format!("Saving\u{2026} {size}"),
            None => "Saving\u{2026}".into(),
        },
        Progress::Saved => "Saved".into(),
        Progress::Failed("") => "Cancelled".into(),
        Progress::Failed(reason) => format!("Failed: {reason}"),
    }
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
        Kind::Bookmarks => bookmarks::read(|list| pages(list.iter(), &filter)),
        Kind::Downloads => DOWNLOADS.with(|list| {
            list.borrow()
                .iter()
                .rev()
                .filter(|download| {
                    filter.is_empty() || download.name.to_lowercase().contains(&filter)
                })
                .map(|download| {
                    (
                        download.path.clone(),
                        row(&download.name, progress_text(download.progress)),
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
            // One still saving is its `.part` file.
            let file = match progress {
                Some(Progress::Saving(..)) => format!("{key}.part"),
                _ => key.clone(),
            };
            let file = HSTRING::from(format!("/select,\"{file}\""));
            crate::window::shell_open(w!("explorer.exe"), PCWSTR(file.as_ptr()))
        } else if progress == Some(Progress::Saved) {
            let key = HSTRING::from(key.as_str());
            crate::window::shell_open(PCWSTR(key.as_ptr()), PCWSTR::null())
        } else if let Some(Progress::Saving(..)) = progress {
            // Opening one still saving offers to stop it.
            let name = DOWNLOADS.with(|list| {
                list.borrow()
                    .iter()
                    .find(|download| download.path == key)
                    .map(|download| download.name.clone())
                    .unwrap_or_default()
            });
            let answer = MessageBoxW(
                Some(crate::window::hwnd()),
                &HSTRING::from(format!(
                    "\u{201c}{name}\u{201d} is still saving. Cancel the download?"
                )),
                w!("Download"),
                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
            );
            if answer == IDYES {
                crate::privacy::cancel_download(&key);
            }
            return false;
        } else {
            toolbar::toast(if progress == Some(Progress::Failed("")) {
                "That download was cancelled."
            } else {
                "That download failed."
            });
            return false;
        }
    };
    if !opened {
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
    // The matches of each rank, newest first; no more than can be shown are kept, so
    // a short typed text matching thousands of bookmarks stays quick. The lists are
    // read in place, not copied.
    let mut found: [Vec<(String, String)>; 3] = Default::default();
    let mut look = |url: &String, title: &String| {
        if found.iter().flatten().any(|(known, _)| known == url) {
            return;
        }
        if let Some(rank) = suggestion_rank(&typed, url, title) {
            let same_rank = &mut found[usize::from(rank)];
            if same_rank.len() < MAX_SUGGESTIONS {
                same_rank.push((url.clone(), title.clone()));
            }
        }
    };
    state::with(|browser| {
        for (url, title) in browser.history.iter().rev() {
            look(url, title);
        }
    });
    bookmarks::read(|list| {
        for (url, title) in list {
            look(url, title);
        }
    });
    let found: Vec<(String, String)> = found.into_iter().flatten().take(MAX_SUGGESTIONS).collect();
    if found.is_empty() {
        return close_suggestions();
    }
    let (keys, rows): (Vec<String>, Vec<panel::Row>) = found
        .into_iter()
        .map(|(url, title)| {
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
