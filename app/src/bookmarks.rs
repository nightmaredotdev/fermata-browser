//! Bookmarks, kept in a plain text file next to `preferences.json` (`bookmarks.txt`,
//! one `address<TAB>title` per line) and read the first time they are needed.
//! `Ctrl+D` bookmarks the page, or removes its bookmark; `Ctrl+B` lists them under the
//! address box (see `lists`). A bookmarks file exported from any browser (HTML) can be
//! imported from the menu.

use crate::state;
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use url::Url;

const FILE: &str = "bookmarks.txt";
/// More than anyone keeps; it bounds what a stray import can add.
const MAX_BOOKMARKS: usize = 20_000;
/// Bookmark files larger than this are refused instead of read.
const MAX_IMPORT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_TITLE: usize = 300;

thread_local! {
    /// The bookmarks, oldest first; `None` until the file is read.
    static BOOKMARKS: RefCell<Option<Vec<(String, String)>>> = const { RefCell::new(None) };
}

fn path() -> PathBuf {
    state::config_path(FILE)
}

fn with<R>(change: impl FnOnce(&mut Vec<(String, String)>) -> R) -> R {
    BOOKMARKS.with(|cell| {
        let mut cell = cell.borrow_mut();
        let list = cell.get_or_insert_with(|| {
            fs::read_to_string(path())
                .map(|text| parse_file(&text))
                .unwrap_or_default()
        });
        change(list)
    })
}

fn parse_file(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (url, title) = line.split_once('\t').unwrap_or((line, ""));
            web_address(url).map(|url| (url, title.to_owned()))
        })
        .take(MAX_BOOKMARKS)
        .collect()
}

/// Writes the file whole, through a temporary file, so a crash never leaves half of it.
fn save(list: &[(String, String)]) -> Result<(), String> {
    let mut text = String::new();
    for (url, title) in list {
        text.push_str(url);
        text.push('\t');
        text.push_str(title);
        text.push('\n');
    }
    let path = path();
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text)
        .and_then(|()| fs::rename(&temporary, &path))
        .map_err(|error| format!("Could not save the bookmarks: {error}"))
}

/// Only web pages are bookmarked.
fn web_address(text: &str) -> Option<String> {
    let url = Url::parse(text.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.into())
}

/// One line of text, without the tabs and line breaks the file uses.
fn clean_title(title: &str) -> String {
    let title: String = title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_TITLE)
        .collect();
    title
}

/// Reads the bookmarks in place (address, title), without copying them.
pub fn read<R>(look: impl FnOnce(&[(String, String)]) -> R) -> R {
    with(|list| look(list))
}

pub fn contains(url: &str) -> bool {
    with(|list| list.iter().any(|(address, _)| address == url))
}

/// Bookmarks the page, or removes its bookmark; `Ok(true)` when it was added.
pub fn toggle(url: &str, title: &str) -> Result<bool, String> {
    let url = web_address(url).ok_or("Only web pages can be bookmarked.")?;
    with(|list| {
        let added = if let Some(index) = list.iter().position(|(address, _)| *address == url) {
            list.remove(index);
            false
        } else if list.len() >= MAX_BOOKMARKS {
            return Err("There are too many bookmarks.".into());
        } else {
            list.push((url, clean_title(title)));
            true
        };
        save(list)?;
        Ok(added)
    })
}

pub fn remove(url: &str) -> Result<(), String> {
    with(|list| {
        list.retain(|(address, _)| address != url);
        save(list)
    })
}

/// Adds the bookmarks of an exported bookmarks file (the HTML format every browser
/// exports) that are not bookmarked yet; returns how many were added.
pub fn import(file: &std::path::Path) -> Result<usize, String> {
    let size = fs::metadata(file)
        .map_err(|error| format!("Could not read that file: {error}"))?
        .len();
    if size > MAX_IMPORT_BYTES {
        return Err("That file is too large to be a bookmarks file.".into());
    }
    let bytes = fs::read(file).map_err(|error| format!("Could not read that file: {error}"))?;
    let found = parse_html(&String::from_utf8_lossy(&bytes));
    if found.is_empty() {
        return Err("No bookmarks were found in that file.".into());
    }
    with(|list| {
        let before = list.len();
        for (url, title) in found {
            if list.len() >= MAX_BOOKMARKS {
                break;
            }
            if !list.iter().any(|(address, _)| *address == url) {
                list.push((url, title));
            }
        }
        let added = list.len() - before;
        if added > 0 {
            save(list)?;
        }
        Ok(added)
    })
}

/// The links of a bookmarks file: `<A HREF="address" ...>title</A>`.
fn parse_html(text: &str) -> Vec<(String, String)> {
    // ASCII lowercase keeps every byte where it was, so positions carry over.
    let lower = text.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = lower[from..].find("<a ").map(|at| from + at) {
        let Some(tag_end) = lower[start..].find('>').map(|at| start + at) else {
            break;
        };
        from = tag_end + 1;
        let tag = &lower[start..tag_end];
        let Some(href) = tag.find("href=\"").map(|at| start + at + 6) else {
            continue;
        };
        let Some(href_end) = lower[href..tag_end].find('"').map(|at| href + at) else {
            continue;
        };
        let title_end = lower[from..].find("</a").map_or(from, |at| from + at);
        if let Some(url) = web_address(&decode_entities(&text[href..href_end])) {
            let title = clean_title(&decode_entities(&text[from..title_end]));
            found.push((url, title));
        }
        from = title_end;
    }
    found
}

fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest
            .find(';')
            .filter(|end| *end <= 10)
            .and_then(|end| Some((entity_char(&rest[1..end])?, end)));
        match entity {
            Some((character, end)) => {
                decoded.push(character);
                rest = &rest[end + 1..];
            }
            None => {
                decoded.push('&');
                rest = &rest[1..];
            }
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity_char(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_bookmarks_are_read() {
        let file = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p>
    <DT><H3 ADD_DATE="1">Folder</H3>
    <DL><p>
        <DT><A HREF="https://example.com/a?x=1&amp;y=2" ADD_DATE="1" ICON="data:x">Tom &amp; Jerry&#39;s &#x41;</A>
        <dt><a href="javascript:alert(1)">Script</a>
        <DT><A HREF="http://example.org/">  Two
 lines	here </A>
        <DT><A HREF="https://example.com/a?x=1&amp;y=2">Again</A>
    </DL><p>
</DL>"#;
        let found = parse_html(file);
        assert_eq!(
            found,
            vec![
                (
                    "https://example.com/a?x=1&y=2".to_owned(),
                    "Tom & Jerry's A".to_owned()
                ),
                (
                    "http://example.org/".to_owned(),
                    "Two lines here".to_owned()
                ),
                (
                    "https://example.com/a?x=1&y=2".to_owned(),
                    "Again".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn the_file_round_trips_and_skips_what_is_not_a_web_page() {
        let parsed = parse_file(
            "https://a.example/\tA page\nfile:///C:/x\tLocal\nnot a url\nhttps://b.example/x\n",
        );
        assert_eq!(
            parsed,
            vec![
                ("https://a.example/".to_owned(), "A page".to_owned()),
                ("https://b.example/x".to_owned(), String::new()),
            ]
        );
    }

    #[test]
    fn broken_entities_are_kept_as_text() {
        assert_eq!(
            decode_entities("a & b &bogus; &#xZZ; &amp"),
            "a & b &bogus; &#xZZ; &amp"
        );
        assert_eq!(decode_entities("&lt;b&gt; &#8364;"), "<b> \u{20ac}");
    }
}
