//! Updating, only when asked ("Check for updates" in the settings menu): Fermata never
//! looks by itself. Windows' own `curl.exe` asks GitHub for the newest release of
//! Fermata (GitHub sees the address it comes from, as any site would). When it is newer,
//! Fermata asks before downloading its zip, which must match the SHA-256 GitHub lists
//! for it, unpacks it with Windows' `tar.exe`, and puts its `Fermata.exe` in place of
//! the running one (Windows lets a running program be renamed, not replaced: the old
//! one is renamed `<name>-old.exe` and deleted at the next start). Fermata then closes
//! and starts the new one, which reopens the tabs, asleep. The helpers run hidden and
//! are checked on a timer, so the window never waits on them; the files stay in
//! `%APPDATA%\Fermata\update` until the next start.

use crate::ublock::Helper;
use crate::{state, toolbar, window};
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};

const RELEASES: &str =
    "https://api.github.com/repos/nightmaredotdev/fermata-browser/releases?per_page=1";
/// The tabs to reopen, kept across the restart.
const TABS: &str = "tabs.txt";

enum Step {
    Idle,
    Asking(Helper),
    /// The download, and the SHA-256 it must have.
    Downloading(Helper, String),
    Unpacking(Helper),
}

thread_local! {
    static STEP: RefCell<Step> = const { RefCell::new(Step::Idle) };
    /// Set once the new exe is in place: it starts when this one has closed.
    static RESTART: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn folder() -> PathBuf {
    state::config_path("update")
}

/// Asks GitHub for the newest release.
pub fn check() {
    if STEP.with(|step| !matches!(*step.borrow(), Step::Idle)) {
        return;
    }
    let folder = folder();
    let _ = fs::remove_dir_all(&folder);
    let _ = fs::create_dir_all(&folder);
    match fetch(RELEASES, "release.json") {
        Some(helper) => {
            STEP.with(|step| *step.borrow_mut() = Step::Asking(helper));
            toolbar::toast("Looking for a newer Fermata\u{2026}");
            window::set_timer(window::UPDATE_TIMER, 500);
        }
        None => failed("Could not look for updates."),
    }
}

/// Checks on the helper at work (on `UPDATE_TIMER`).
pub fn poll() {
    let running = STEP.with(|step| match &*step.borrow() {
        Step::Asking(helper) | Step::Downloading(helper, _) | Step::Unpacking(helper) => {
            helper.running()
        }
        Step::Idle => false,
    });
    if running {
        return;
    }
    let step = STEP.with(|step| std::mem::replace(&mut *step.borrow_mut(), Step::Idle));
    match step {
        Step::Idle => window::kill_timer(window::UPDATE_TIMER),
        Step::Asking(_) => asked(),
        Step::Downloading(_, sha) => downloaded(&sha),
        Step::Unpacking(_) => unpacked(),
    }
}

fn asked() {
    let current = env!("CARGO_PKG_VERSION");
    let release = fs::read(folder().join("release.json"))
        .ok()
        .and_then(crate::json::parse);
    let Some(release) = release.as_ref().map(|list| &list[0]) else {
        return failed("Could not reach GitHub to look for updates.");
    };
    let version = release["tag_name"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches('v')
        .to_owned();
    if !newer(&version, current) {
        window::kill_timer(window::UPDATE_TIMER);
        return toolbar::toast(&format!("Fermata {current} is the newest"));
    }
    let asset = release["assets"].as_array().and_then(|assets| {
        assets.iter().find(|asset| {
            asset["name"]
                .as_str()
                .is_some_and(|name| name.ends_with(".zip"))
        })
    });
    let (Some(url), Some(sha)) = (
        asset.and_then(|asset| asset["browser_download_url"].as_str()),
        asset.and_then(|asset| asset["digest"].as_str()?.strip_prefix("sha256:")),
    ) else {
        return failed("The newest release has nothing Fermata can update from.");
    };
    window::kill_timer(window::UPDATE_TIMER);
    let question = HSTRING::from(format!(
        "Fermata {version} is out (this is {current}).\n\nDownload it and restart into it? \
         The tabs come back."
    ));
    if unsafe {
        MessageBoxW(
            Some(window::hwnd()),
            &question,
            w!("Fermata"),
            MB_YESNO | MB_ICONQUESTION,
        )
    } != IDYES
    {
        return;
    }
    match fetch(url, "download.zip") {
        Some(helper) => {
            STEP.with(|step| *step.borrow_mut() = Step::Downloading(helper, sha.to_owned()));
            toolbar::toast(&format!("Downloading Fermata {version}\u{2026}"));
            window::set_timer(window::UPDATE_TIMER, 500);
        }
        None => failed("Could not start the download."),
    }
}

fn downloaded(sha: &str) {
    let folder = folder();
    let zip = folder.join("download.zip");
    let matches = fs::read(&zip)
        .ok()
        .and_then(|bytes| crate::ublock::sha256_hex(&bytes))
        .is_some_and(|found| found.eq_ignore_ascii_case(sha));
    if !matches {
        return failed("The download failed, or did not match its checksum.");
    }
    let unpacked = folder.join("unpacked");
    let _ = fs::create_dir_all(&unpacked);
    let arguments = format!("-xf \"{}\" -C \"{}\"", zip.display(), unpacked.display());
    match Helper::start("tar.exe", &arguments) {
        Some(helper) => STEP.with(|step| *step.borrow_mut() = Step::Unpacking(helper)),
        None => failed("Could not unpack the update."),
    }
}

fn unpacked() {
    window::kill_timer(window::UPDATE_TIMER);
    let new = fs::read_dir(folder().join("unpacked"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("fermata.exe"))
        });
    let (Some(new), Ok(exe)) = (new, std::env::current_exe()) else {
        return failed("The update holds no Fermata.exe.");
    };
    let old = old_exe(&exe);
    let _ = fs::remove_file(&old);
    if fs::rename(&exe, &old).is_err() {
        return failed("Could not put the update in place (is the folder read-only?).");
    }
    if fs::copy(&new, &exe).is_err() {
        let _ = fs::rename(&old, &exe);
        return failed("Could not put the update in place.");
    }
    let tabs = state::with(|browser| crate::recovery::list(browser)).unwrap_or_default();
    let _ = fs::write(folder().join(TABS), tabs);
    RESTART.with(|restart| *restart.borrow_mut() = Some(exe));
    window::close();
}

/// Downloads `url` (https only, following redirects) into `file` in the update folder.
fn fetch(url: &str, file: &str) -> Option<Helper> {
    let arguments = format!(
        "--silent --fail --location --proto =https --output \"{}\" {url}",
        folder().join(file).display()
    );
    Helper::start("curl.exe", &arguments)
}

fn failed(message: &str) {
    window::kill_timer(window::UPDATE_TIMER);
    STEP.with(|step| *step.borrow_mut() = Step::Idle);
    toolbar::toast(message);
}

/// Where the running exe goes while the new one takes its place.
fn old_exe(exe: &Path) -> PathBuf {
    let stem = exe
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Fermata");
    exe.with_file_name(format!("{stem}-old.exe"))
}

/// At the end, once Fermata has closed: starts the new exe, if one was put in place.
pub fn restart_if_updated() {
    if let Some(exe) = RESTART.with(|restart| restart.borrow_mut().take()) {
        let exe = HSTRING::from(exe.as_os_str());
        window::shell_open(PCWSTR(exe.as_ptr()), PCWSTR::null());
    }
}

/// At start: removes what an update left (the old exe, the download) and returns the
/// tabs it kept, to reopen.
pub fn after_start(config_dir: &Path) -> Option<String> {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(old_exe(&exe));
    }
    let folder = config_dir.join("update");
    let tabs = fs::read_to_string(folder.join(TABS)).ok();
    let _ = fs::remove_dir_all(folder);
    tabs.filter(|tabs| !tabs.trim().is_empty())
}

/// Whether version `a` comes after `b`: `1.0.0` after `1.0.0-beta.15`, after
/// `1.0.0-beta.9`.
fn newer(a: &str, b: &str) -> bool {
    fn key(version: &str) -> (Vec<u64>, bool, u64) {
        let (core, pre) = version.split_once('-').unwrap_or((version, ""));
        let numbers = core
            .split('.')
            .map(|part| part.parse().unwrap_or(0))
            .collect();
        let pre_number = pre
            .rsplit('.')
            .next()
            .and_then(|part| part.parse().ok())
            .unwrap_or(0);
        (numbers, pre.is_empty(), pre_number)
    }
    key(a) > key(b)
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions_compare_as_releases_do() {
        assert!(newer("1.0.0-beta.16", "1.0.0-beta.15"));
        assert!(newer("1.0.0-beta.10", "1.0.0-beta.9"));
        assert!(newer("1.0.0", "1.0.0-beta.15"));
        assert!(newer("1.0.1", "1.0.0"));
        assert!(!newer("1.0.0-beta.15", "1.0.0-beta.15"));
        assert!(!newer("1.0.0-beta.14", "1.0.0-beta.15"));
        assert!(!newer("", "1.0.0-beta.15"));
    }
}
