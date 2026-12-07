//! Copies are cleared from the clipboard after 10 seconds, as KeePassXC does with
//! passwords, and when Still closes, unless something else was copied since. That
//! covers addresses copied from the address bar and text copied in pages.
//!
//! Address-bar copies are also kept out of Windows' clipboard history (Win+V), cloud
//! clipboard sync and clipboard managers. Page copies cannot be marked that way (the
//! engine puts them on the clipboard itself, and Windows records them before Still
//! could), so with clipboard history on, their entries are deleted from it instead.

use crate::{state, window};
use std::cell::Cell;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::ApplicationModel::DataTransfer::{
    Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats,
};
use windows::Foundation::EventHandler;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

const UNICODE_TEXT: u32 = 13;
const CLEAR_AFTER_MS: u32 = 10_000;

thread_local! {
    /// The clipboard's sequence number right after the last copy from Still; 0 for none.
    static OWN: Cell<u32> = const { Cell::new(0) };
    /// Set once Still listens for clipboard history changes.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
}

/// A page copy whose clipboard history entry is still to be deleted.
struct Pending {
    /// When it was copied, less a second of leeway (100 ns units since 1601).
    since: i64,
    /// Its text; `None` for an image.
    text: Option<String>,
    /// Given up after this, in case Windows never records it.
    until: Instant,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

/// Puts bytes on the open clipboard in `format`.
unsafe fn put(format: u32, bytes: &[u8]) {
    let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else {
        return;
    };
    let target = GlobalLock(memory).cast::<u8>();
    if target.is_null() {
        let _ = GlobalFree(Some(memory));
        return;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
    let _ = GlobalUnlock(memory);
    // On success the clipboard owns the memory.
    if SetClipboardData(format, Some(HANDLE(memory.0))).is_err() {
        let _ = GlobalFree(Some(HGLOBAL(memory.0)));
    }
}

/// Copies text, kept out of history and sync, and starts the clearing timer.
pub fn copy(text: &str) {
    unsafe {
        if text.is_empty() || OpenClipboard(Some(window::hwnd())).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let utf16: Vec<u8> = text
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        put(UNICODE_TEXT, &utf16);
        put(
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            &[0],
        );
        put(
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            &0u32.to_le_bytes(),
        );
        put(
            RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
            &0u32.to_le_bytes(),
        );
        let _ = CloseClipboard();
    }
    remember();
}

/// Starts the clearing timer for what the clipboard holds now.
fn remember() {
    OWN.set(unsafe { GetClipboardSequenceNumber() });
    window::set_timer(window::CLIPBOARD_TIMER, CLEAR_AFTER_MS);
}

/// The clipboard changed: if a page copied (the engine's browser process owns the
/// clipboard), the copy is cleared later too.
pub fn changed() {
    let owner = unsafe { GetClipboardOwner() };
    let Ok(owner) = owner else {
        return;
    };
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(owner, Some(&mut process)) };
    let engine = state::with(|browser| {
        browser
            .tabs
            .iter()
            .find_map(crate::state::Tab::live_view)
            .and_then(|view| {
                let mut id = 0;
                unsafe { view.core.BrowserProcessId(&mut id) }
                    .ok()
                    .map(|()| id)
            })
    })
    .flatten();
    if process != 0 && engine == Some(process) {
        remember();
        forget_from_history();
    }
}

/// The text on the clipboard, if any.
fn clipboard_text() -> Option<String> {
    unsafe {
        OpenClipboard(Some(window::hwnd())).ok()?;
        let text = GetClipboardData(UNICODE_TEXT).ok().and_then(|data| {
            let memory = HGLOBAL(data.0);
            let start = GlobalLock(memory).cast::<u16>();
            if start.is_null() {
                return None;
            }
            let mut length = 0;
            while *start.add(length) != 0 {
                length += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(start, length));
            let _ = GlobalUnlock(memory);
            Some(text)
        });
        let _ = CloseClipboard();
        text
    }
}

/// Deletes a page copy's entry from Windows' clipboard history (Win+V), if history is
/// on, the moment Windows records it: once at once, when Windows says history changed,
/// and once more a second later in case that notice was missed.
fn forget_from_history() {
    let since = {
        let time = unsafe { GetSystemTimeAsFileTime() };
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as i64 - 10_000_000
    };
    if let Ok(mut pending) = PENDING.lock() {
        pending.push(Pending {
            since,
            text: clipboard_text(),
            until: Instant::now() + Duration::from_secs(5),
        });
    }
    if !WATCHING.replace(true) {
        let watching = Clipboard::HistoryChanged(&EventHandler::new(|_, _| {
            sweep_soon(0);
            Ok(())
        }));
        if watching.is_err() {
            WATCHING.set(false);
        }
    }
    sweep_soon(0);
    sweep_soon(1000);
}

/// Deletes the pending entries off the window's thread, after `delay_ms`.
fn sweep_soon(delay_ms: u64) {
    if PENDING.lock().map_or(true, |pending| pending.is_empty()) {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        // Windows' clipboard class only works on a single-threaded COM thread.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return;
            }
            let _ = sweep();
            CoUninitialize();
        }
    });
}

/// Deletes the entries of pending page copies that clipboard history holds now. A text
/// copy matches entries recorded since it with exactly its text, so copies from other
/// apps stay; an image matches the newest entry since it without text.
fn sweep() -> windows::core::Result<()> {
    let Ok(mut pending) = PENDING.lock() else {
        return Ok(());
    };
    let now = Instant::now();
    pending.retain(|copy| copy.until > now);
    if pending.is_empty() {
        return Ok(());
    }
    if !Clipboard::IsHistoryEnabled()? {
        pending.clear();
        return Ok(());
    }
    let result = Clipboard::GetHistoryItemsAsync()?.get()?;
    if result.Status()? != ClipboardHistoryItemsResultStatus::Success {
        return Ok(());
    }
    let format = StandardDataFormats::Text()?;
    let mut entries = Vec::new();
    for item in result.Items()? {
        let at = item.Timestamp()?.UniversalTime;
        let content = item.Content()?;
        let text = if content.Contains(&format)? {
            Some(content.GetTextAsync()?.get()?.to_string_lossy())
        } else {
            None
        };
        entries.push((at, text, item));
    }
    pending.retain(|copy| {
        let mut found = false;
        match &copy.text {
            Some(text) => {
                for (at, entry_text, item) in &entries {
                    if *at >= copy.since && entry_text.as_ref() == Some(text) {
                        let _ = Clipboard::DeleteItemFromHistory(item);
                        found = true;
                    }
                }
            }
            None => {
                let newest = entries
                    .iter()
                    .filter(|(at, entry_text, _)| *at >= copy.since && entry_text.is_none())
                    .max_by_key(|(at, _, _)| *at);
                if let Some((_, _, item)) = newest {
                    let _ = Clipboard::DeleteItemFromHistory(item);
                    found = true;
                }
            }
        }
        !found
    });
    Ok(())
}

/// Clears the clipboard if it still holds Still's last copy.
pub fn clear() {
    window::kill_timer(window::CLIPBOARD_TIMER);
    let own = OWN.replace(0);
    unsafe {
        // No owner window: this also runs after the window has closed.
        if own != 0 && GetClipboardSequenceNumber() == own && OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}
