//! With "Clear copies after 10 seconds" on, copies are cleared from the clipboard after
//! 10 seconds, as KeePassXC does with passwords, and when Fermata closes, unless
//! something else was copied since. That covers addresses copied from the address bar
//! and text copied in pages.
//!
//! Copies are kept out of Windows' clipboard history (Win+V), cloud clipboard sync and
//! clipboard managers by marking them with Windows' exclusion formats, so Windows never
//! records them. Fermata writes address-bar copies itself, and page copies where it can:
//! `copy.js` cancels a page's copy and keeps it, and Fermata writes it (see
//! `privacy::take_copy`); the menu's copy items are Fermata's own (see
//! `privacy::own_copy_items`). Copies the engine still writes (a cut, a page copying
//! through `navigator.clipboard`, an image that could not be read) Windows records at
//! once, so Fermata takes them over: it keeps what the page
//! copied (minus the page's address that Chromium adds, twice), waits for Windows to record
//! it, deletes that entry (which also empties the clipboard: Windows does so when the
//! newest entry goes), and puts the copy back, marked. Pasting works throughout but
//! for that instant.

use crate::{state, window};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::ApplicationModel::DataTransfer::{
    Clipboard, ClipboardHistoryItemsResultStatus, StandardDataFormats,
};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardOwner, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW};

const UNICODE_TEXT: u32 = 13;
const CLEAR_AFTER_MS: u32 = 10_000;
/// Formats Windows makes from others, or held as something else than plain memory;
/// they are not taken over.
const NOT_TAKEN: [u32; 10] = [1, 2, 3, 7, 9, 14, 16, 0x80, 0x82, 0x83];
/// The page's address, which Chromium adds to every copy.
const SOURCE_URL: &str = "Chromium internal source URL";

/// Clipboard formats and their bytes.
pub type Formats = Vec<(u32, Vec<u8>)>;

thread_local! {
    /// The clipboard's sequence number right after the last copy from Fermata; 0 for none.
    static OWN: Cell<u32> = const { Cell::new(0) };
    /// A page copy being taken over: its formats, and the clipboard's sequence number
    /// while it held it.
    static TAKEN: RefCell<Option<(Formats, u32)>> = const { RefCell::new(None) };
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

/// Puts the formats that keep a copy out of history, sync and clipboard managers on
/// the open clipboard.
unsafe fn put_exclusions() {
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
}

/// Copies text, kept out of history and sync, and starts the clearing timer.
pub fn copy(text: &str) {
    if !text.is_empty() {
        write_copy(text, "");
    }
}

/// Writes copied text, and its formatted version (HTML) if any, kept out of history
/// and sync, and starts the clearing timer.
pub fn write_copy(text: &str, html: &str) {
    let utf16: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut formats = vec![(UNICODE_TEXT, utf16)];
    if !html.is_empty() {
        let format = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
        formats.push((format, html_format(html)));
    }
    write_formats(&formats);
}

/// Writes formats, kept out of history and sync, and starts the clearing timer.
pub fn write_formats(formats: &Formats) {
    unsafe {
        if OpenClipboard(Some(window::hwnd())).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        for (format, bytes) in formats {
            put(*format, bytes);
        }
        put_exclusions();
        let _ = CloseClipboard();
    }
    remember();
}

/// Windows' HTML clipboard format: a header giving the byte offsets of the markup and
/// of the copied fragment inside it.
fn html_format(fragment: &str) -> Vec<u8> {
    const BEFORE: &str = "<html><body><!--StartFragment-->";
    const AFTER: &str = "<!--EndFragment--></body></html>";
    let header = |start: usize| {
        let fragment_start = start + BEFORE.len();
        let fragment_end = fragment_start + fragment.len();
        format!(
            "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{:010}\r\n\
             StartFragment:{fragment_start:010}\r\nEndFragment:{fragment_end:010}\r\n",
            fragment_end + AFTER.len()
        )
    };
    let start = header(0).len();
    format!("{}{BEFORE}{fragment}{AFTER}", header(start)).into_bytes()
}

/// The most pixels "Copy image" decodes: 40 megapixels, 160 MB as a bitmap. That covers
/// 8K screenshots and nearly every photo; a larger image is not copied.
pub const MAX_IMAGE_PIXELS: u64 = 40_000_000;

/// The size in bytes of a `width` x `height` image decoded at four bytes a pixel, or
/// `None` if it is empty or over `MAX_IMAGE_PIXELS` (computed without overflow).
fn decoded_size(width: u32, height: u32) -> Option<usize> {
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    if pixels == 0 || pixels > MAX_IMAGE_PIXELS {
        return None;
    }
    usize::try_from(pixels.checked_mul(4)?).ok()
}

/// Windows' decoder for an image's first frame. The decoder reads `image` in place, so
/// it must not outlive it.
unsafe fn first_frame(
    image: &[u8],
) -> Option<(
    windows::Win32::Graphics::Imaging::IWICImagingFactory,
    windows::Win32::Graphics::Imaging::IWICBitmapFrameDecode,
)> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let stream = factory.CreateStream().ok()?;
    stream.InitializeFromMemory(image).ok()?;
    let decoder = factory
        .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
        .ok()?;
    let frame = decoder.GetFrame(0).ok()?;
    Some((factory, frame))
}

/// An image's width and height, read from its header without decoding its pixels;
/// `None` if Windows cannot decode it.
pub fn image_size(image: &[u8]) -> Option<(u32, u32)> {
    unsafe {
        let (_, frame) = first_frame(image)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        (width > 0 && height > 0).then_some((width, height))
    }
}

/// The menu's "Copy image", decoded only now it is chosen. An image over
/// `MAX_IMAGE_PIXELS` is not copied, and a toast says why.
pub fn copy_image(image: &[u8], width: u32, height: u32) {
    if decoded_size(width, height).is_none() {
        return crate::toolbar::toast("Not copied: the image is larger than 40 megapixels.");
    }
    match image_formats(image) {
        Some(formats) => write_formats(&formats),
        None => crate::toolbar::toast("The image could not be copied."),
    }
}

/// An image's clipboard formats: a bitmap (decoded by Windows' image decoders: PNG,
/// JPEG, GIF, BMP, WebP and more), and the PNG itself if it is one, which keeps
/// transparency. `None` if Windows cannot decode it, or it is over `MAX_IMAGE_PIXELS`.
fn image_formats(image: &[u8]) -> Option<Formats> {
    use windows::Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppBGRA, IWICPalette, WICBitmapDitherTypeNone,
        WICBitmapPaletteTypeCustom,
    };
    // The bitmap's header, then its pixels, decoded straight into place: one buffer of
    // the image's full size, not two.
    const HEADER: usize = 40;
    let (width, height, mut bitmap) = unsafe {
        let (factory, frame) = first_frame(image)?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height).ok()?;
        let size = decoded_size(width, height)?;
        let mut bitmap = Vec::new();
        bitmap.try_reserve_exact(HEADER.checked_add(size)?).ok()?;
        // A device-independent bitmap's header.
        for value in [HEADER as u32, width, height] {
            bitmap.extend_from_slice(&value.to_le_bytes());
        }
        bitmap.extend_from_slice(&1u16.to_le_bytes());
        bitmap.extend_from_slice(&32u16.to_le_bytes());
        bitmap.extend_from_slice(&0u32.to_le_bytes());
        bitmap.extend_from_slice(&u32::try_from(size).ok()?.to_le_bytes());
        bitmap.extend_from_slice(&[0; 16]);
        bitmap.resize(HEADER + size, 0);
        converter
            .CopyPixels(
                std::ptr::null(),
                width.checked_mul(4)?,
                &mut bitmap[HEADER..],
            )
            .ok()?;
        (width, height, bitmap)
    };
    // The decoder gives the rows from the top down; a bitmap lists them from the bottom
    // up, so they are swapped in place.
    let row = width as usize * 4;
    let rows = height as usize;
    let pixels = &mut bitmap[HEADER..];
    for top in 0..rows / 2 {
        let bottom = rows - 1 - top;
        let (upper, lower) = pixels.split_at_mut(bottom * row);
        upper[top * row..(top + 1) * row].swap_with_slice(&mut lower[..row]);
    }
    const DIB: u32 = 8;
    let mut formats = vec![(DIB, bitmap)];
    if image.starts_with(b"\x89PNG") {
        let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
        formats.push((png, image.to_vec()));
    }
    Some(formats)
}

/// Decodes base64 (as the engine sends binary resources).
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => return None,
        };
        buffer = buffer << 6 | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    Some(bytes)
}

/// Starts the clearing timer for what the clipboard holds now, if copies are cleared.
fn remember() {
    if !state::with(|browser| browser.config.privacy.clear_copies).unwrap_or(false) {
        OWN.set(0);
        return window::kill_timer(window::CLIPBOARD_TIMER);
    }
    OWN.set(unsafe { GetClipboardSequenceNumber() });
    window::set_timer(window::CLIPBOARD_TIMER, CLEAR_AFTER_MS);
}

/// The clipboard changed: if a page copied (the engine's browser process owns the
/// clipboard), Fermata takes the copy over.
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
    if process == 0 || engine != Some(process) {
        return;
    }
    let formats = read_all();
    if formats.is_empty() {
        return;
    }
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let text = formats
        .iter()
        .find(|(format, _)| *format == UNICODE_TEXT)
        .map(|(_, bytes)| {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|&unit| unit != 0)
                .collect();
            String::from_utf16_lossy(&units)
        });
    TAKEN.set(Some((formats, sequence)));
    let since = {
        let time = unsafe { GetSystemTimeAsFileTime() };
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as i64 - 10_000_000
    };
    let window = window::hwnd().0 as isize;
    std::thread::spawn(move || {
        // Windows' clipboard class only works on a single-threaded COM thread.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
                let _ = forget_entry(sequence, text.as_deref(), since);
                CoUninitialize();
            }
            let _ = PostMessageW(
                Some(HWND(window as *mut _)),
                window::WM_CLIPBOARD_BACK,
                WPARAM(0),
                LPARAM(0),
            );
        }
    });
}

/// Every format on the clipboard that can be put back as it is.
fn read_all() -> Formats {
    let mut formats = Vec::new();
    unsafe {
        if OpenClipboard(Some(window::hwnd())).is_err() {
            return formats;
        }
        let mut format = 0;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            let name = format_name(format);
            if NOT_TAKEN.contains(&format) || name.as_deref() == Some(SOURCE_URL) {
                continue;
            }
            let Ok(data) = GetClipboardData(format) else {
                continue;
            };
            let memory = HGLOBAL(data.0);
            let size = GlobalSize(memory);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                continue;
            }
            let mut bytes = std::slice::from_raw_parts(start, size).to_vec();
            if name.as_deref() == Some("HTML Format") {
                bytes = without_source_url(bytes);
            }
            formats.push((format, bytes));
            let _ = GlobalUnlock(memory);
        }
        let _ = CloseClipboard();
    }
    formats
}

/// Windows' HTML clipboard format, minus the `SourceURL:` line in its header (the
/// page's address); the header's byte offsets move up by the line's length.
fn without_source_url(html: Vec<u8>) -> Vec<u8> {
    // The header is plain ASCII lines before the markup.
    let header_end = html.iter().position(|&byte| byte == b'<').unwrap_or(0);
    let Some(start) = html[..header_end]
        .windows(10)
        .position(|window| window == b"SourceURL:")
    else {
        return html;
    };
    let end = html[start..header_end]
        .iter()
        .position(|&byte| byte == b'\n')
        .map_or(header_end, |index| start + index + 1);
    let removed = end - start;
    let mut header = String::new();
    for line in String::from_utf8_lossy(&html[..start]).split_inclusive('\n') {
        let field = ["StartHTML:", "EndHTML:", "StartFragment:", "EndFragment:"]
            .into_iter()
            .find(|field| line.starts_with(field));
        let number = field.and_then(|field| {
            let digits = line[field.len()..].trim_end();
            Some((field, digits.len(), digits.parse::<usize>().ok()?))
        });
        match number {
            Some((field, width, offset)) if offset >= end => {
                let ending = &line[field.len() + width..];
                header.push_str(&format!("{field}{:0width$}{ending}", offset - removed));
            }
            _ => header.push_str(line),
        }
    }
    // Offsets keep their width, so the header keeps its length.
    if header.len() != start {
        return html;
    }
    let mut out = header.into_bytes();
    out.extend_from_slice(&html[end..]);
    out
}

/// A registered format's name; `None` for Windows' own formats.
fn format_name(format: u32) -> Option<String> {
    if format < 0xC000 {
        return None;
    }
    let mut name = [0u16; 128];
    let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
    usize::try_from(length)
        .ok()
        .map(|length| String::from_utf16_lossy(&name[..length]))
}

/// Waits (up to two seconds) for Windows to record the page copy in clipboard history,
/// if history is on, and deletes its entry. A text copy matches an entry recorded since
/// it with exactly its text; an image matches the newest entry since it without text.
/// Stops if something else is copied meanwhile.
fn forget_entry(sequence: u32, text: Option<&str>, since: i64) -> windows::core::Result<()> {
    if !Clipboard::IsHistoryEnabled()? {
        return Ok(());
    }
    let format = StandardDataFormats::Text()?;
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until {
        if unsafe { GetClipboardSequenceNumber() } != sequence {
            return Ok(());
        }
        let result = Clipboard::GetHistoryItemsAsync()?.get()?;
        if result.Status()? == ClipboardHistoryItemsResultStatus::Success {
            let mut found = None;
            for item in result.Items()? {
                let at = item.Timestamp()?.UniversalTime;
                if at < since {
                    continue;
                }
                let content = item.Content()?;
                let entry = if content.Contains(&format)? {
                    Some(content.GetTextAsync()?.get()?.to_string_lossy())
                } else {
                    None
                };
                if entry.as_deref() == text && found.as_ref().is_none_or(|(newest, _)| at > *newest)
                {
                    found = Some((at, item));
                }
            }
            if let Some((_, item)) = found {
                Clipboard::DeleteItemFromHistory(&item)?;
                // Windows empties the clipboard with it; the copy goes back after.
                let emptied = Instant::now() + Duration::from_millis(500);
                while unsafe { GetClipboardSequenceNumber() } == sequence
                    && Instant::now() < emptied
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

/// Puts a taken-over page copy back on the clipboard, marked to stay out of history,
/// unless something else was copied meanwhile.
pub fn put_back() {
    let Some((formats, sequence)) = TAKEN.take() else {
        return;
    };
    unsafe {
        let unchanged = GetClipboardSequenceNumber() == sequence;
        if !unchanged && CountClipboardFormats() != 0 {
            return;
        }
        if OpenClipboard(Some(window::hwnd())).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        for (format, bytes) in &formats {
            put(*format, bytes);
        }
        put_exclusions();
        let _ = CloseClipboard();
    }
    remember();
}

/// Clears the clipboard if it still holds Fermata's last copy.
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

#[cfg(test)]
mod tests {
    use super::{decoded_size, image_formats, image_size, without_source_url};

    #[test]
    fn image_sizes_are_capped_without_overflow() {
        assert_eq!(decoded_size(4, 3), Some(48));
        assert_eq!(decoded_size(8_000, 5_000), Some(160_000_000));
        assert_eq!(decoded_size(40_000_000, 1), Some(160_000_000));
        assert_eq!(decoded_size(8_000, 5_001), None);
        assert_eq!(decoded_size(0, 10), None);
        assert_eq!(decoded_size(u32::MAX, u32::MAX), None);
        assert_eq!(decoded_size(u32::MAX, 1), None);
    }

    #[test]
    fn copied_images_are_bottom_up_bitmaps() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // A BMP file, 2 x 3 pixels, rows from the top down; every pixel of row r is r.
        let mut file = b"BM".to_vec();
        for value in [54 + 24u32, 0, 54, 40, 2] {
            file.extend_from_slice(&value.to_le_bytes());
        }
        file.extend_from_slice(&(-3i32).to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&32u16.to_le_bytes());
        for value in [0u32, 24, 0, 0, 0, 0] {
            file.extend_from_slice(&value.to_le_bytes());
        }
        for row in 0..3u8 {
            file.extend_from_slice(&[row, row, row, 255].repeat(2));
        }
        assert_eq!(image_size(&file), Some((2, 3)));
        let formats = image_formats(&file).expect("decoded");
        let bitmap = &formats[0].1;
        assert_eq!(bitmap.len(), 40 + 24);
        assert_eq!(&bitmap[8..12], &3u32.to_le_bytes());
        // Bottom-up: the last row of the image comes first.
        let rows: Vec<u8> = bitmap[40..].chunks(8).map(|row| row[0]).collect();
        assert_eq!(rows, [2, 1, 0]);
        assert!(bitmap[40..].chunks(8).all(|row| row[..3] == row[4..7]));
    }

    #[test]
    fn html_copies_lose_the_page_address() {
        let markup = "<html><body><!--StartFragment-->hi<!--EndFragment--></body></html>";
        let url = "SourceURL:https://example.com/page\r\n";
        let header = |start: usize, url: &str| {
            format!(
                "Version:0.9\r\nStartHTML:{start:010}\r\nEndHTML:{:010}\r\n\
                 StartFragment:{:010}\r\nEndFragment:{:010}\r\n{url}",
                start + markup.len(),
                start + 32,
                start + 34,
            )
        };
        let start = header(0, url).len();
        let copied = format!("{}{markup}", header(start, url));
        let start = header(0, "").len();
        let expected = format!("{}{markup}", header(start, ""));
        let stripped = String::from_utf8(without_source_url(copied.into_bytes())).unwrap();
        assert_eq!(stripped, expected);
        let fragment = &stripped[start + 32..start + 34];
        assert_eq!(fragment, "hi");
        // Without the line, nothing changes.
        assert_eq!(
            without_source_url(expected.clone().into_bytes()),
            expected.into_bytes()
        );
    }
}
