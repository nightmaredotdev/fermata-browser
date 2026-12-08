//! uBlock Origin Lite, the content blocker by uBlock Origin's author, made for
//! current Chromium (full uBlock Origin needs Manifest V2, which Chromium no longer
//! runs). With "Block ads with uBlock Origin Lite" on, Still downloads the version
//! below from its official GitHub release, once, checks it against the release's
//! SHA-256, and unpacks it into `%APPDATA%\org.stillbrowser.app\ublock`. Its rules run
//! inside the engine, so it costs little memory (about 30 MB once idle). The main
//! profile loads it before its first page; isolated tabs are InPrivate, where the
//! engine runs no extensions, so only Still's own list blocks there. Newer versions
//! come with Still releases, so nothing unchecked is ever loaded.
//!
//! The download and unpacking use Windows' own `curl.exe` and `tar.exe`, started
//! hidden and checked on a timer, so Still's window never waits on them.

use crate::{browser, state, toolbar, window};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Profile7, ICoreWebView2_13,
};
use webview2_com::ProfileAddBrowserExtensionCompletedHandler;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const VERSION: &str = "2026.1204.2038";
const URL: &str = "https://github.com/uBlockOrigin/uBOL-home/releases/download/2026.1204.2038/uBOLite_2026.1204.2038.edge.zip";
const SHA256: &str = "b12e0d231bee817eeeea5dcb47747ac4c8b1b01d080e99f1037a58d9d6d2fa8b";
/// What runs once the profile has it.
type Then = Rc<RefCell<Option<Box<dyn FnOnce()>>>>;

enum Step {
    Idle,
    Downloading(Helper),
    Unpacking(Helper),
}

/// A hidden helper process (curl or tar).
struct Helper(HANDLE);

impl Helper {
    /// Starts `tool` (in System32) with `arguments`; paths are quoted by the caller.
    fn start(tool: &str, arguments: &str) -> Option<Helper> {
        let file = HSTRING::from(system_tool(tool).as_os_str());
        let parameters = HSTRING::from(arguments);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpFile: windows::core::PCWSTR(file.as_ptr()),
            lpParameters: windows::core::PCWSTR(parameters.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        unsafe { ShellExecuteExW(&mut info) }.ok()?;
        (!info.hProcess.is_invalid()).then_some(Helper(info.hProcess))
    }

    fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

thread_local! {
    static STEP: RefCell<Step> = const { RefCell::new(Step::Idle) };
    /// Profiles that loaded it in this run (by name); pages waiting for one to finish.
    static LOADED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn root() -> PathBuf {
    state::with(|browser| browser.config_dir.join("ublock")).unwrap_or_default()
}

fn folder() -> PathBuf {
    root().join(VERSION)
}

fn wanted() -> bool {
    state::with(|browser| browser.blocking()).unwrap_or(false)
}

/// On, and unpacked: the engine starts with extensions allowed.
pub fn ready() -> bool {
    wanted() && folder().join("manifest.json").is_file()
}

fn system_tool(name: &str) -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&windows).join("System32").join(name)
}

/// Gets it if it is on and not here yet (after the switch is turned on, or at start).
pub fn ensure() {
    if !wanted() || ready() || STEP.with(|step| !matches!(*step.borrow(), Step::Idle)) {
        return;
    }
    let _ = fs::create_dir_all(root());
    let zip = root().join("download.zip");
    let _ = fs::remove_file(&zip);
    let arguments = format!(
        "--silent --fail --location --proto =https --output \"{}\" {URL}",
        zip.display()
    );
    match Helper::start("curl.exe", &arguments) {
        Some(helper) => {
            STEP.with(|step| *step.borrow_mut() = Step::Downloading(helper));
            toolbar::toast("Downloading uBlock Origin Lite\u{2026}");
            window::set_timer(window::UBLOCK_TIMER, 500);
        }
        None => failed("Could not start the download of uBlock Origin Lite."),
    }
}

/// Checks on the download or unpacking (on `UBLOCK_TIMER`).
pub fn poll() {
    let step = STEP.with(|step| std::mem::replace(&mut *step.borrow_mut(), Step::Idle));
    match step {
        Step::Idle => window::kill_timer(window::UBLOCK_TIMER),
        // What the helpers left is checked instead of their exit codes: the download
        // against its checksum, the unpacked folder for its manifest.
        Step::Downloading(helper) if helper.running() => {
            STEP.with(|step| *step.borrow_mut() = Step::Downloading(helper));
        }
        Step::Downloading(_) => unpack(),
        Step::Unpacking(helper) if helper.running() => {
            STEP.with(|step| *step.borrow_mut() = Step::Unpacking(helper));
        }
        Step::Unpacking(_) => installed(),
    }
}

fn unpack() {
    let zip = root().join("download.zip");
    let matches = fs::read(&zip)
        .ok()
        .and_then(|bytes| sha256_hex(&bytes))
        .as_deref()
        == Some(SHA256);
    if !matches {
        let _ = fs::remove_file(&zip);
        return failed(
            "Could not download uBlock Origin Lite (missing, or not matching its checksum).",
        );
    }
    let unpacking = root().join("unpacking");
    let _ = fs::remove_dir_all(&unpacking);
    let _ = fs::create_dir_all(&unpacking);
    let arguments = format!("-xf \"{}\" -C \"{}\"", zip.display(), unpacking.display());
    match Helper::start("tar.exe", &arguments) {
        Some(helper) => STEP.with(|step| *step.borrow_mut() = Step::Unpacking(helper)),
        None => failed("Could not unpack uBlock Origin Lite."),
    }
}

fn installed() {
    window::kill_timer(window::UBLOCK_TIMER);
    let root = root();
    let _ = fs::remove_file(root.join("download.zip"));
    let unpacking = root.join("unpacking");
    if !unpacking.join("manifest.json").is_file() || fs::rename(&unpacking, folder()).is_err() {
        let _ = fs::remove_dir_all(&unpacking);
        return failed("Could not unpack uBlock Origin Lite.");
    }
    // Older versions are not needed any more.
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.file_name() != VERSION {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    toolbar::toast("uBlock Origin Lite is on");
    browser::run(browser::Action::RestartEngine);
}

fn failed(message: &str) {
    window::kill_timer(window::UBLOCK_TIMER);
    STEP.with(|step| *step.borrow_mut() = Step::Idle);
    let _ = fs::remove_dir_all(root().join("unpacking"));
    toolbar::toast(message);
}

/// Deletes the unpacked copy (the switch was turned off).
pub fn remove() {
    let _ = fs::remove_dir_all(root());
}

fn profile_name(core: &ICoreWebView2) -> Option<(ICoreWebView2Profile7, String)> {
    unsafe {
        let profile = core.cast::<ICoreWebView2_13>().ok()?.Profile().ok()?;
        let mut name = windows::core::PWSTR::null();
        profile.ProfileName(&mut name).ok()?;
        let text = name.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        // Isolated tabs are InPrivate, where the engine runs no extensions; Still's
        // own list still blocks there.
        let mut private = windows::core::BOOL::default();
        profile.IsInPrivateModeEnabled(&mut private).ok()?;
        if private.as_bool() {
            return None;
        }
        Some((profile.cast().ok()?, text))
    }
}

/// Runs `then` once the page's profile has uBlock Origin Lite (at once if it is off
/// or already loaded), so even the first page is filtered.
pub fn before_first_page(core: &ICoreWebView2, then: impl FnOnce() + 'static) {
    if !ready() {
        return then();
    }
    let Some((profile, name)) = profile_name(core) else {
        return then();
    };
    if LOADED.with(|loaded| loaded.borrow().contains(&name)) {
        return then();
    }
    LOADED.with(|loaded| loaded.borrow_mut().push(name));
    // Shared, so the page opens whether loading answers or fails at once.
    let then: Then = Rc::new(RefCell::new(Some(Box::new(then))));
    let run = |then: &Then| {
        let then = then.borrow_mut().take();
        if let Some(then) = then {
            then();
        }
    };
    let pending = then.clone();
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |_, _| {
        run(&pending);
        Ok(())
    }));
    let path = HSTRING::from(folder().as_os_str());
    if let Err(error) = unsafe { profile.AddBrowserExtension(&path, &handler) } {
        eprintln!("Still could not load uBlock Origin Lite: {error}");
        run(&then);
    }
}

/// SHA-256 through Windows (BCrypt), as lowercase hex.
fn sha256_hex(bytes: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut digest = [0u8; 32];
    let status = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut digest) };
    status
        .is_ok()
        .then(|| digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_the_standard_vector() {
        assert_eq!(
            sha256_hex(b"abc").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
