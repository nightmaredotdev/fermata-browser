//! Notes: a small text panel over the page for jotting things down while browsing. The
//! text lives only in the edit control, so it lasts until Fermata closes and is never
//! written to disk. `Escape` or the notes shortcut hides it; the text stays.

use crate::{browser, toolbar, window};
use std::cell::Cell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDTH: i32 = 340;
const HEIGHT: i32 = 280;
const MARGIN: i32 = 12;
const INSET: i32 = 10;
const EM_SETSEL: u32 = 0x00b1;
const EM_LINESCROLL: u32 = 0x00b6;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_WANTRETURN: u32 = 0x1000;

thread_local! {
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    static EDIT: Cell<isize> = const { Cell::new(0) };
    static EDIT_PROC: Cell<isize> = const { Cell::new(0) };
    /// Set when a key press was handled, so its character is dropped.
    static SUPPRESS_CHAR: Cell<bool> = const { Cell::new(false) };
}

fn handle(cell: &'static std::thread::LocalKey<Cell<isize>>) -> Option<HWND> {
    let value = cell.get();
    (value != 0).then_some(HWND(value as *mut _))
}

fn scaled(value: i32) -> i32 {
    value * unsafe { GetDpiForWindow(window::hwnd()) }.max(96) as i32 / 96
}

/// Shows the notes, focuses them if shown elsewhere, or hides them if they have focus.
pub fn toggle() {
    unsafe {
        match handle(&WINDOW) {
            Some(notes) if IsWindowVisible(notes).as_bool() => {
                if GetForegroundWindow() == notes {
                    hide();
                } else {
                    focus(notes);
                }
            }
            existing => {
                if let Some(notes) = existing.or_else(create) {
                    show(notes);
                }
            }
        }
    }
}

/// Keeps the notes out of captures whenever the main window is.
pub fn match_capture() {
    if let Some(notes) = handle(&WINDOW) {
        window::copy_capture(notes);
    }
}

unsafe fn show(notes: HWND) {
    let mut frame = RECT::default();
    let _ = GetWindowRect(window::hwnd(), &mut frame);
    let (width, height) = (scaled(WIDTH), scaled(HEIGHT));
    let left = frame.right - width - scaled(MARGIN);
    let top = frame.top + toolbar::height_px() + scaled(MARGIN);
    if let (Some(edit), Some((font, ..))) = (handle(&EDIT), toolbar::notes_style()) {
        SendMessageW(
            edit,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
    let _ = SetWindowPos(
        notes,
        Some(HWND_TOP),
        left,
        top,
        width,
        height,
        SWP_SHOWWINDOW,
    );
    focus(notes);
}

unsafe fn focus(notes: HWND) {
    let _ = SetForegroundWindow(notes);
    if let Some(edit) = handle(&EDIT) {
        let _ = SetFocus(Some(edit));
    }
}

unsafe fn hide() {
    if let Some(notes) = handle(&WINDOW) {
        let _ = ShowWindow(notes, SW_HIDE);
    }
    browser::run(browser::Action::FocusPage);
}

fn create() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("FermataNotes"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let notes = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("FermataNotes"),
            w!("Notes"),
            WS_POPUP | WS_CLIPCHILDREN,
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
        WINDOW.set(notes.0 as isize);
        let edit = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!(""),
            // No scroll bar: the caret scrolls the text, and the wheel (see `edit_proc`).
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN),
            0,
            0,
            0,
            0,
            Some(notes),
            None,
            Some(instance.into()),
            None,
        )
        .ok()?;
        EDIT.set(edit.0 as isize);
        let previous = SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
        EDIT_PROC.set(previous);
        window::copy_capture(notes);
        Some(notes)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_ACTIVATE if (wparam.0 & 0xffff) as u32 != WA_INACTIVE => {
            if let Some(edit) = handle(&EDIT) {
                let _ = SetFocus(Some(edit));
            }
            return LRESULT(0);
        }
        WM_SIZE => {
            if let Some(edit) = handle(&EDIT) {
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                let inset = scaled(INSET);
                let _ = MoveWindow(
                    edit,
                    inset,
                    inset,
                    (rect.right - 2 * inset).max(0),
                    (rect.bottom - 2 * inset).max(0),
                    true,
                );
            }
            return LRESULT(0);
        }
        WM_CTLCOLOREDIT => {
            if let Some((_, ink, panel, _, brush)) = toolbar::notes_style() {
                let dc = HDC(wparam.0 as *mut _);
                SetTextColor(dc, ink);
                SetBkColor(dc, panel);
                return LRESULT(brush.0 as isize);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            if let Some((_, _, _, stroke, brush)) = toolbar::notes_style() {
                FillRect(dc, &rect, brush);
                let border = CreateSolidBrush(stroke);
                FrameRect(dc, &rect, border);
                let _ = DeleteObject(border.into());
            }
            let _ = EndPaint(hwnd, &paint);
            return LRESULT(0);
        }
        // Closing it (Alt+F4) only hides it, keeping the text.
        WM_CLOSE => {
            hide();
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let key = wparam.0 as u32;
            if key == u32::from(VK_ESCAPE.0) {
                SUPPRESS_CHAR.set(true);
                hide();
                return LRESULT(0);
            }
            if let Some(action) = crate::privacy::forwarded_shortcut(key) {
                SUPPRESS_CHAR.set(true);
                if action == "notes" {
                    hide();
                } else {
                    browser::shortcut(action, None);
                }
                return LRESULT(0);
            }
            // A multi-line edit has no Ctrl+A of its own, and Ctrl+Backspace would put
            // in a box character.
            if GetKeyState(i32::from(VK_CONTROL.0)) < 0 {
                if key == u32::from(b'A') {
                    SUPPRESS_CHAR.set(true);
                    SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
                if key == u32::from(VK_BACK.0) || key == u32::from(VK_DELETE.0) {
                    SUPPRESS_CHAR.set(true);
                    toolbar::delete_word(hwnd, key == u32::from(VK_DELETE.0));
                    return LRESULT(0);
                }
            }
        }
        WM_CHAR | WM_SYSCHAR if SUPPRESS_CHAR.replace(false) => return LRESULT(0),
        // A text box without a scroll bar ignores the wheel: three lines a notch.
        WM_MOUSEWHEEL => {
            let notches = i32::from(((wparam.0 >> 16) & 0xffff) as u16 as i16) / 120;
            SendMessageW(
                hwnd,
                EM_LINESCROLL,
                Some(WPARAM(0)),
                Some(LPARAM((-3 * notches) as isize)),
            );
            return LRESULT(0);
        }
        _ => {}
    }
    let previous: WNDPROC = std::mem::transmute(EDIT_PROC.get());
    CallWindowProcW(previous, hwnd, message, wparam, lparam)
}
