//! Copies are cleared from the clipboard after 10 seconds, as KeePassXC does with
//! passwords, and when Still closes, unless something else was copied since. That
//! covers addresses copied from the address bar and text copied in pages.
//!
//! Address-bar copies are also kept out of Windows' clipboard history (Win+V), cloud
//! clipboard sync and clipboard managers. Page copies cannot be: the engine puts them
//! on the clipboard itself, and Windows records them before Still could mark them.

use crate::{state, window};
use std::cell::Cell;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

const UNICODE_TEXT: u32 = 13;
const CLEAR_AFTER_MS: u32 = 10_000;

thread_local! {
    /// The clipboard's sequence number right after the last copy from Still; 0 for none.
    static OWN: Cell<u32> = const { Cell::new(0) };
}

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
    }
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
