//! Tabs after a crash. While Fermata runs, the addresses and titles of its open tabs
//! (not isolated tabs, which are like a private window, nor the link preview) are kept
//! in `tabs.txt` in the session folder, written a moment after they change. Closing
//! Fermata deletes the folder with it; after a crash (or Windows shutting down with
//! Fermata open) the folder is left, and the next start reads the list before deleting
//! it. `Ctrl+Shift+T` (while no tab was closed since) or the menu's "Reopen N tabs from
//! last time" then brings them back asleep, so only the tab that was active loads.

use crate::state::{self, HOME_URL};
use crate::window;
use std::cell::RefCell;
use std::fs;
use std::path::Path;

const FILE: &str = "tabs.txt";
/// How long after a change the list is written, so a burst of changes writes once.
const WRITE_AFTER_MS: u32 = 2000;

/// A tab from last time: address, title, whether it was the active one.
pub type Saved = (String, String, bool);

thread_local! {
    /// What `tabs.txt` holds now.
    static WRITTEN: RefCell<String> = const { RefCell::new(String::new()) };
    /// Tabs left by the last run, until reopened.
    static LEFT: RefCell<Vec<Saved>> = const { RefCell::new(Vec::new()) };
}

/// The most a list may weigh: hundreds of tabs with long addresses stay well under
/// 1 MB, so a larger file is not one Fermata wrote, and is not read into memory.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// The list a session folder left, if it has one.
pub fn read(session: &Path) -> Option<String> {
    let path = session.join(FILE);
    if fs::metadata(&path).ok()?.len() > MAX_BYTES {
        return None;
    }
    fs::read_to_string(path)
        .ok()
        .filter(|text| !text.trim().is_empty())
}

fn parse(text: &str) -> Vec<Saved> {
    text.lines()
        .filter_map(|line| {
            let (active, line) = match line.strip_prefix('*') {
                Some(rest) => (true, rest),
                None => (false, line.strip_prefix(' ')?),
            };
            let (url, title) = line.split_once('\t').unwrap_or((line, ""));
            let web = url.starts_with("https://") || url.starts_with("http://");
            web.then(|| (url.to_owned(), title.to_owned(), active))
        })
        .collect()
}

/// At start: the tabs the last run left, offered with a toast.
pub fn offer(text: Option<String>) {
    let tabs = text.as_deref().map(parse).unwrap_or_default();
    if tabs.is_empty() {
        return;
    }
    let count = tabs.len();
    LEFT.with(|left| *left.borrow_mut() = tabs);
    crate::toolbar::toast(&format!(
        "{count} tab{} from last time: Ctrl+Shift+T reopens {}",
        if count == 1 { "" } else { "s" },
        if count == 1 { "it" } else { "them" }
    ));
}

/// At start after an update: the tabs from before, reopened at once (asleep).
pub fn reopen(text: &str) {
    let tabs = parse(text);
    if !tabs.is_empty() {
        LEFT.with(|left| *left.borrow_mut() = tabs);
        crate::browser::run(crate::browser::Action::ReopenLeft);
    }
}

/// How many tabs from last time wait to be reopened.
pub fn waiting() -> usize {
    LEFT.with(|left| left.borrow().len())
}

/// The tabs from last time, once.
pub fn take() -> Vec<Saved> {
    LEFT.with(|left| std::mem::take(&mut *left.borrow_mut()))
}

/// The tabs changed: the list is written shortly.
pub fn changed() {
    window::set_timer(window::RECOVERY_TIMER, WRITE_AFTER_MS);
}

/// One line per tab: `*` for the active one (a space otherwise), the address, a tab
/// and the title.
pub fn list(browser: &state::Browser) -> String {
    let mut text = String::new();
    for tab in &browser.tabs {
        let web = tab.url.starts_with("https://") || tab.url.starts_with("http://");
        if !web || tab.url == HOME_URL || tab.jar.is_some() || browser.glance == Some(tab.id) {
            continue;
        }
        let clean = |text: &str| text.replace(['\t', '\r', '\n'], " ");
        text.push(if tab.active { '*' } else { ' ' });
        text.push_str(&clean(&tab.url));
        text.push('\t');
        text.push_str(&clean(&tab.title));
        text.push('\n');
    }
    text
}

/// Writes the list if it changed (on `RECOVERY_TIMER`).
pub fn write() {
    window::kill_timer(window::RECOVERY_TIMER);
    let Some((text, folder)) = state::with(|browser| {
        (!browser.closing).then(|| (list(browser), browser.session_dir.clone()))
    })
    .flatten() else {
        return;
    };
    if WRITTEN.with(|written| *written.borrow() == text) {
        return;
    }
    // Written beside and renamed over, so a crash while writing leaves the last list.
    let path = folder.join(FILE);
    let next = folder.join("tabs.tmp");
    if fs::write(&next, &text).is_ok() && fs::rename(&next, &path).is_ok() {
        WRITTEN.with(|written| *written.borrow_mut() = text);
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, read, FILE, MAX_BYTES};

    #[test]
    fn oversized_lists_are_not_read() {
        let folder = std::env::temp_dir().join(format!("fermata-recovery-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(FILE), "*https://example.com/\tExample\n").unwrap();
        let normal = read(&folder);
        std::fs::write(folder.join(FILE), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        let oversized = read(&folder);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(normal.as_deref(), Some("*https://example.com/\tExample\n"));
        assert_eq!(oversized, None);
        assert_eq!(read(&folder), None);
    }

    #[test]
    fn the_list_reads_back() {
        let text = " https://a.example/\tA\n*https://b.example/x\tB: two\nstill:home\t\n \
                    javascript:alert(1)\tC\n https://c.example/\t\n";
        assert_eq!(
            parse(text),
            vec![
                ("https://a.example/".into(), "A".into(), false),
                ("https://b.example/x".into(), "B: two".into(), true),
                ("https://c.example/".into(), String::new(), false),
            ]
        );
    }
}
