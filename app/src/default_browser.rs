//! Fermata as the default browser. Windows lets an app only offer itself: Fermata writes
//! the entries a browser needs under `HKEY_CURRENT_USER` (no administrator rights) and
//! opens Windows' default-apps page on Fermata, where the user picks it for web links.
//! The entries point at this copy of `Fermata.exe`, which takes the link as its first
//! argument (see `main`). Nothing is written until this is chosen from the menu, and
//! "Remove from Windows" deletes every entry again.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const NAME: &str = "Fermata";
/// What a web link opens with.
const PROG_ID: &str = r"Software\Classes\FermataURL";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\Fermata";
/// The entries of Fermata's old name, Still.
const OLD_NAME: &str = "Still";
const OLD_PROG_ID: &str = r"Software\Classes\StillURL";
const OLD_CLIENT: &str = r"Software\Clients\StartMenuInternet\Still";
const REGISTERED: &str = r"Software\RegisteredApplications";

fn exe() -> Option<String> {
    Some(std::env::current_exe().ok()?.to_str()?.to_owned())
}

fn link_command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

fn set(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    let name = name.map(HSTRING::from);
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            name.as_ref()
                .map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr())),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    };
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Windows refused the browser entries ({}).",
            result.0
        ))
    }
}

fn get(key: &str) -> Option<String> {
    let key = HSTRING::from(key);
    registry_text(PCWSTR(key.as_ptr()), PCWSTR::null())
}

/// A text setting of the Windows user (under `HKEY_CURRENT_USER`); `name` null for the
/// key's default value.
pub fn registry_text(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    loop {
        let mut size = (buffer.len() * 2) as u32;
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        // Longer than the buffer (a long proxy bypass list, say): read again into one
        // of the size Windows gave, which also covers a value that grew meanwhile.
        if result == ERROR_MORE_DATA && size as usize > buffer.len() * 2 {
            buffer.resize(size as usize / 2 + 1, 0);
            continue;
        }
        if result != ERROR_SUCCESS {
            return None;
        }
        let length = (size as usize / 2).saturating_sub(1).min(buffer.len());
        return String::from_utf16(&buffer[..length]).ok();
    }
}

/// Whether Windows knows this copy of Fermata as a browser.
pub fn is_registered() -> bool {
    exe().is_some_and(|exe| {
        get(&format!(r"{PROG_ID}\shell\open\command")) == Some(link_command(&exe))
    })
}

/// Offers Fermata to Windows as a browser, then opens the page where it is picked.
pub fn register() -> Result<(), String> {
    write_entries()?;
    changed();
    crate::window::shell_open(
        windows::core::w!("ms-settings:defaultapps?registeredAppUser=Fermata"),
        PCWSTR::null(),
    );
    Ok(())
}

/// Fermata was called Still: if Still was offered to Windows as a browser, Fermata is
/// offered in its place (Windows then asks again which browser opens links, if it was
/// Still).
pub fn rename_entries() {
    if get(OLD_CLIENT).is_none() {
        return;
    }
    delete_entries(OLD_NAME, OLD_CLIENT, OLD_PROG_ID);
    let _ = write_entries();
    changed();
}

fn write_entries() -> Result<(), String> {
    let exe = exe().ok_or("Could not find Fermata's own file.")?;
    let icon = format!("\"{exe}\",0");
    let capabilities = format!(r"{CLIENT}\Capabilities");
    set(PROG_ID, None, "Fermata web page")?;
    set(&format!(r"{PROG_ID}\DefaultIcon"), None, &icon)?;
    set(
        &format!(r"{PROG_ID}\shell\open\command"),
        None,
        &link_command(&exe),
    )?;
    set(CLIENT, None, NAME)?;
    set(&format!(r"{CLIENT}\DefaultIcon"), None, &icon)?;
    set(
        &format!(r"{CLIENT}\shell\open\command"),
        None,
        &format!("\"{exe}\""),
    )?;
    set(&capabilities, Some("ApplicationName"), NAME)?;
    set(
        &capabilities,
        Some("ApplicationDescription"),
        "A private, low-RAM web browser.",
    )?;
    set(&capabilities, Some("ApplicationIcon"), &icon)?;
    for scheme in ["http", "https"] {
        set(
            &format!(r"{capabilities}\URLAssociations"),
            Some(scheme),
            "FermataURL",
        )?;
    }
    set(REGISTERED, Some(NAME), &capabilities)
}

/// Deletes every entry `register` wrote.
pub fn unregister() {
    delete_entries(NAME, CLIENT, PROG_ID);
    changed();
}

fn delete_entries(name: &str, client: &str, prog_id: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(REGISTERED),
            &HSTRING::from(name),
        );
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(client));
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(prog_id));
    }
}

/// Tells Windows the link associations changed.
fn changed() {
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}
