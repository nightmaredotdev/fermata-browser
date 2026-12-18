//! Logins from KeePassXC. A shortcut (Ctrl+Shift+L) asks a running KeePassXC, over its
//! browser-integration pipe, for the logins saved for the active page's site, and
//! fills one in. Nothing runs until the shortcut is pressed, and no password is kept:
//! each press asks again, and pressing again on the same page fills the next login.
//!
//! The protocol is keepassxc-browser's: messages are JSON, and all but the key
//! exchange are encrypted with NaCl crypto_box. KeePassXC itself matches logins to the
//! site's address, which Fermata reads from the page's real URL, so a lookalike site gets
//! nothing. The first use pairs Fermata with KeePassXC, which asks the user to approve
//! it; the pairing key is kept encrypted for the Windows user (DPAPI).
//!
//! The pipe is read on the UI thread with a short timer, so waiting for KeePassXC (for
//! example while the user approves or unlocks) never blocks Fermata.

use crate::json::{json, Value};
use crate::{state, toolbar, window};
use crypto_box::aead::Aead;
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use url::Url;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING,
};
use windows::Win32::System::Pipes::PeekNamedPipe;

const FILL_SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/fill.js"));
/// How often the pipe is checked while a request waits.
const POLL_MS: u32 = 25;
/// Most replies come at once; approving Fermata or unlocking the database takes a person.
const QUICK: Duration = Duration::from_secs(5);
const PERSON: Duration = Duration::from_secs(120);
/// Pressing the shortcut again this soon on the same page fills the next login.
const NEXT_WITHIN: Duration = Duration::from_secs(20);
const PAIRING_FILE: &str = "keepassxc.bin";

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Keys,
    Associate,
    Test,
    Logins,
}

struct Request {
    pipe: HANDLE,
    secret: SecretKey,
    client_id: String,
    host_key: Option<PublicKey>,
    /// The nonce of the message waiting for its reply.
    nonce: [u8; 24],
    step: Step,
    deadline: Instant,
    received: Vec<u8>,
    tab: u64,
    url: String,
    host: String,
    /// Which of the site's logins to fill.
    index: usize,
    /// A pairing made during this request, saved once it works.
    pairing: Option<Pairing>,
    /// KeePassXC is showing its unlock dialog; the request goes on once it unlocks.
    unlocking: bool,
}

#[derive(Clone)]
struct Pairing {
    id: String,
    key: String,
}

struct Last {
    tab: u64,
    host: String,
    index: usize,
    at: Instant,
}

thread_local! {
    static REQUEST: RefCell<Option<Request>> = const { RefCell::new(None) };
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// The shortcut: fills a login for the page (the active one's for `None`).
pub fn fill(id: Option<u64>) {
    // A request only waiting for a database to open starts over, so a press after
    // opening or creating one works even if KeePassXC did not announce it.
    match REQUEST.with(|request| request.borrow().as_ref().map(|r| r.unlocking)) {
        Some(true) => finish(None),
        Some(false) => return toolbar::toast("Still waiting for KeePassXC."),
        None => {}
    }
    let Some((tab, url)) = page_of(id) else {
        return toolbar::toast("Open a sign-in page first.");
    };
    let host = url.host_str().unwrap_or_default().to_owned();
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let host = format!("{host}{port}");
    let index = LAST.with(|last| {
        last.borrow()
            .as_ref()
            .filter(|last| last.tab == tab && last.host == host && last.at.elapsed() < NEXT_WITHIN)
            .map_or(0, |last| last.index + 1)
    });
    let Some(pipe) = open_pipe() else {
        return toolbar::toast("KeePassXC isn't open, or its browser integration is off.");
    };
    let secret = SecretKey::from(random::<32>());
    let mut request = Request {
        pipe,
        client_id: base64_encode(&random::<24>()),
        host_key: None,
        nonce: random::<24>(),
        step: Step::Keys,
        deadline: Instant::now() + QUICK,
        received: Vec::new(),
        tab,
        url: url.to_string(),
        host,
        index,
        pairing: None,
        unlocking: false,
        secret,
    };
    let message = json!({
        "action": "change-public-keys",
        "publicKey": base64_encode(request.secret.public_key().as_bytes()),
        "nonce": base64_encode(&request.nonce),
        "clientID": request.client_id,
    });
    if !write(&request, &message) {
        unsafe {
            let _ = CloseHandle(request.pipe);
        }
        return toolbar::toast("Could not reach KeePassXC.");
    }
    request.deadline = Instant::now() + QUICK;
    REQUEST.with(|slot| *slot.borrow_mut() = Some(request));
    window::set_timer(window::KEEPASS_TIMER, POLL_MS);
}

/// The timer: reads what KeePassXC sent and takes the next step.
pub fn poll() {
    let outcome = REQUEST.with(|slot| {
        let mut slot = slot.borrow_mut();
        let request = slot.as_mut()?;
        Some(advance(request))
    });
    match outcome {
        None | Some(Ok(false)) => {}
        Some(Ok(true)) => finish(None),
        Some(Err(message)) => finish(Some(message)),
    }
}

/// Ends the request, with a message for the user if it failed.
fn finish(message: Option<String>) {
    window::kill_timer(window::KEEPASS_TIMER);
    if let Some(request) = REQUEST.with(|slot| slot.borrow_mut().take()) {
        unsafe {
            let _ = CloseHandle(request.pipe);
        }
    }
    if let Some(message) = message {
        toolbar::toast(&message);
    }
}

/// Returns whether the request is done.
fn advance(request: &mut Request) -> Result<bool, String> {
    if Instant::now() > request.deadline {
        return Err(match request.step {
            Step::Associate => "KeePassXC did not approve Fermata in time.".into(),
            _ if request.unlocking => "No KeePassXC database was opened in time.".into(),
            _ => "KeePassXC did not answer.".into(),
        });
    }
    read(request.pipe, &mut request.received)?;
    let Some(reply) = take_message(&mut request.received) else {
        return Ok(false);
    };
    // KeePassXC also tells connected browsers when a database locks or unlocks.
    if request.unlocking && reply["action"] == "database-unlocked" {
        request.unlocking = false;
        send_check(request)?;
        return Ok(false);
    }
    let expected = match request.step {
        Step::Keys => "change-public-keys",
        Step::Associate => "associate",
        Step::Test => "test-associate",
        Step::Logins => "get-logins",
    };
    if reply["action"]
        .as_str()
        .is_some_and(|action| action != expected)
    {
        return Ok(false);
    }
    if let Some(error) = reply_error(&reply) {
        return failed(request, error);
    }
    match request.step {
        Step::Keys => {
            let key = decode_key(reply["publicKey"].as_str())
                .ok_or("KeePassXC sent an unexpected reply.")?;
            request.host_key = Some(PublicKey::from(key));
            send_check(request)?;
            Ok(false)
        }
        Step::Associate => {
            let reply = open(request, &reply)?;
            if let Some(error) = reply_error(&reply) {
                return failed(request, error);
            }
            let pairing = request.pairing.take().ok_or("Pairing failed.")?;
            let id = reply["id"].as_str().filter(|id| !id.is_empty());
            if reply["success"] != "true" || id.is_none() {
                return Err("KeePassXC did not pair with Fermata.".into());
            }
            let pairing = Pairing {
                id: id.unwrap_or_default().to_owned(),
                key: pairing.key,
            };
            save_pairing(&pairing);
            send_logins(request, &pairing)?;
            Ok(false)
        }
        Step::Test => {
            let reply = open(request, &reply)?;
            if let Some(error) = reply_error(&reply) {
                return failed(request, error);
            }
            match load_pairing().filter(|_| reply["success"] == "true") {
                Some(pairing) => send_logins(request, &pairing)?,
                // Never paired, removed in KeePassXC, or another database is open.
                None => send_associate(request)?,
            }
            Ok(false)
        }
        Step::Logins => {
            let reply = open(request, &reply)?;
            if let Some(error) = reply_error(&reply) {
                return failed(request, error);
            }
            let entries = reply["entries"].as_array().cloned().unwrap_or_default();
            if entries.is_empty() {
                return Err(format!("No login from KeePassXC for {}.", request.host));
            }
            let index = request.index % entries.len();
            let entry = &entries[index];
            let login = entry["login"].as_str().unwrap_or_default().to_owned();
            let password = entry["password"].as_str().unwrap_or_default().to_owned();
            fill_page(request, &login, &password, index, entries.len());
            Ok(true)
        }
    }
}

fn reply_error(reply: &Value) -> Option<(i64, String)> {
    let message = reply["error"].as_str()?;
    let code = reply["errorCode"]
        .as_i64()
        .or_else(|| reply["errorCode"].as_str()?.parse().ok())
        .unwrap_or(0);
    Some((code, message.to_owned()))
}

/// A locked database: KeePassXC shows its unlock dialog (asked for with
/// `triggerUnlock`), and the request goes on when it reports the unlock.
fn failed(request: &mut Request, error: (i64, String)) -> Result<bool, String> {
    if error.0 == 1 && !request.unlocking && request.step != Step::Keys {
        request.unlocking = true;
        request.deadline = Instant::now() + PERSON;
        toolbar::toast("Open your KeePassXC database to fill the login.");
        return Ok(false);
    }
    // The saved pairing is not in this database (removed, or another one is open).
    if error.0 == 8 && request.step == Step::Test {
        send_associate(request)?;
        return Ok(false);
    }
    Err(error_text(error, &request.host))
}

/// Error codes from keepassxc-browser: 1 database locked, 6 denied by the user,
/// 8 pairing failed, 15 no logins found.
fn error_text((code, message): (i64, String), host: &str) -> String {
    match code {
        1 => "No open KeePassXC database. Open one, then press again.".into(),
        6 => "KeePassXC denied access.".into(),
        8 => "KeePassXC did not pair with Fermata.".into(),
        15 => format!("No login from KeePassXC for {host}."),
        _ => format!("KeePassXC: {message}"),
    }
}

fn send_associate(request: &mut Request) -> Result<(), String> {
    let pairing = Pairing {
        id: String::new(),
        key: base64_encode(&random::<32>()),
    };
    let message = json!({
        "action": "associate",
        "key": base64_encode(request.secret.public_key().as_bytes()),
        "idKey": pairing.key,
    });
    request.pairing = Some(pairing);
    toolbar::toast("Approve Fermata in KeePassXC (once).");
    send(request, Step::Associate, message, PERSON, false)
}

/// Checks the saved pairing. Without one, a throwaway pairing is checked instead: that
/// still brings up KeePassXC's unlock window when the database is locked, and an unknown
/// pairing (error 8) then leads to pairing for real.
fn send_check(request: &mut Request) -> Result<(), String> {
    let pairing = load_pairing().unwrap_or_else(|| Pairing {
        id: base64_encode(&random::<16>()),
        key: base64_encode(&random::<32>()),
    });
    send_test(request, &pairing)
}

fn send_test(request: &mut Request, pairing: &Pairing) -> Result<(), String> {
    let message = json!({ "action": "test-associate", "id": pairing.id, "key": pairing.key });
    // A locked database asks the user to unlock it, so this may wait for a person.
    send(request, Step::Test, message, PERSON, true)
}

fn send_logins(request: &mut Request, pairing: &Pairing) -> Result<(), String> {
    let message = json!({
        "action": "get-logins",
        "url": request.url,
        "keys": [{ "id": pairing.id, "key": pairing.key }],
    });
    // A locked database asks the user to unlock it, so this may wait for a person.
    send(request, Step::Logins, message, PERSON, true)
}

/// Encrypts and sends a message, then waits for its reply.
fn send(
    request: &mut Request,
    step: Step,
    message: Value,
    wait: Duration,
    unlock: bool,
) -> Result<(), String> {
    let host_key = request.host_key.as_ref().ok_or("No key from KeePassXC.")?;
    let action = message["action"].clone();
    request.nonce = random::<24>();
    let sealed = SalsaBox::new(host_key, &request.secret)
        .encrypt((&request.nonce).into(), message.to_string().as_bytes())
        .map_err(|_| "Could not encrypt the request.")?;
    let mut envelope = json!({
        "action": action,
        "message": base64_encode(&sealed),
        "nonce": base64_encode(&request.nonce),
        "clientID": request.client_id,
    });
    if unlock {
        envelope["triggerUnlock"] = json!("true");
    }
    if !write(request, &envelope) {
        return Err("Lost the connection to KeePassXC.".into());
    }
    request.step = step;
    request.deadline = Instant::now() + wait;
    Ok(())
}

/// Decrypts a reply. KeePassXC answers with the request's nonce plus one, which ties
/// the reply to the request.
fn open(request: &Request, reply: &Value) -> Result<Value, String> {
    let host_key = request.host_key.as_ref().ok_or("No key from KeePassXC.")?;
    let nonce: [u8; 24] = reply["nonce"]
        .as_str()
        .and_then(base64_decode)
        .and_then(|nonce| nonce.try_into().ok())
        .ok_or("KeePassXC sent an unexpected reply.")?;
    if nonce != incremented(request.nonce) {
        return Err("KeePassXC's reply did not match the request.".into());
    }
    let sealed = reply["message"]
        .as_str()
        .and_then(base64_decode)
        .ok_or("KeePassXC sent an unexpected reply.")?;
    let plain = SalsaBox::new(host_key, &request.secret)
        .decrypt((&nonce).into(), sealed.as_slice())
        .map_err(|_| "Could not decrypt KeePassXC's reply.")?;
    let plain: Value = crate::json::parse(&plain).ok_or("KeePassXC sent an unexpected reply.")?;
    if plain["nonce"].as_str() != reply["nonce"].as_str() {
        return Err("KeePassXC's reply did not match the request.".into());
    }
    Ok(plain)
}

/// libsodium's sodium_increment: the nonce as a little-endian number, plus one.
fn incremented(mut nonce: [u8; 24]) -> [u8; 24] {
    for byte in &mut nonce {
        let (next, carry) = byte.overflowing_add(1);
        *byte = next;
        if !carry {
            break;
        }
    }
    nonce
}

fn fill_page(request: &Request, login: &str, password: &str, index: usize, count: usize) {
    let core = state::with(|browser| {
        browser
            .tabs
            .iter()
            .find(|tab| tab.id == request.tab)?
            .live_view()
    })
    .flatten()
    .map(|view| view.core);
    let Some(core) = core else {
        return toolbar::toast("The tab closed before KeePassXC answered.");
    };
    let arguments = json!([request.host.as_str(), login, password]).to_string();
    let script = format!("({FILL_SCRIPT})(...{arguments})");
    let host = request.host.clone();
    let tab = request.tab;
    let shown = if login.is_empty() {
        "(no username)".to_owned()
    } else {
        login.to_owned()
    };
    LAST.with(|last| {
        *last.borrow_mut() = Some(Last {
            tab,
            host: host.clone(),
            index,
            at: Instant::now(),
        });
    });
    let done =
        webview2_com::ExecuteScriptCompletedHandler::create(Box::new(move |_, result: String| {
            let which = if count > 1 {
                format!(" ({} of {count}; press again for the next)", index + 1)
            } else {
                String::new()
            };
            let message = match result.trim_matches('"') {
                "both" | "password" | "login" => format!("Filled {shown} for {host}{which}."),
                "moved" => "The page changed before the login arrived; nothing was filled.".into(),
                _ => format!("No sign-in field found on this page for {shown}."),
            };
            toolbar::toast(&message);
            Ok(())
        }));
    unsafe {
        let _ = core.ExecuteScript(&HSTRING::from(script), &done);
    }
}

/// The active tab's page, if it is a web page.
fn page_of(id: Option<u64>) -> Option<(u64, Url)> {
    let (tab, view) = state::with(|browser| {
        let tab = match id {
            Some(id) => browser.tabs.iter().find(|tab| tab.id == id),
            None => browser.active(),
        };
        tab.map(|tab| (tab.id, tab.live_view()))
    })??;
    let view = view?;
    let url = crate::privacy::read_uri(|raw| unsafe { view.core.Source(raw) })?;
    matches!(url.scheme(), "https" | "http").then_some((tab, url))
}

fn open_pipe() -> Option<HANDLE> {
    // KeePassXC names its pipe after the Windows user.
    let user = std::env::var("USERNAME").ok()?;
    let name = format!(r"\\.\pipe\org.keepassxc.KeePassXC.BrowserServer_{user}");
    unsafe {
        CreateFileW(
            &HSTRING::from(name),
            (windows::Win32::Foundation::GENERIC_READ | windows::Win32::Foundation::GENERIC_WRITE)
                .0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()
    }
}

fn write(request: &Request, message: &Value) -> bool {
    let bytes = message.to_string().into_bytes();
    let mut written = 0u32;
    let ok = unsafe { WriteFile(request.pipe, Some(&bytes), Some(&mut written), None).is_ok() };
    ok && written as usize == bytes.len()
}

/// The most read from the pipe at a time, and the most a reply may add up to: real
/// replies, even with many logins, are a few KB, so anything near this is not KeePassXC
/// answering and is refused rather than held.
const READ_AT_ONCE: u32 = 64 * 1024;
const MAX_REPLY: usize = 4 * 1024 * 1024;

/// Adds whatever is waiting on the pipe to `received`, without blocking.
fn read(pipe: HANDLE, received: &mut Vec<u8>) -> Result<(), String> {
    let mut waiting = 0u32;
    unsafe { PeekNamedPipe(pipe, None, 0, None, Some(&mut waiting), None) }
        .map_err(|_| "Lost the connection to KeePassXC.")?;
    if waiting == 0 {
        return Ok(());
    }
    let mut buffer = vec![0u8; waiting.min(READ_AT_ONCE) as usize];
    let mut count = 0;
    unsafe { ReadFile(pipe, Some(&mut buffer), Some(&mut count), None) }
        .map_err(|_| "Lost the connection to KeePassXC.")?;
    if received.len() + count as usize > MAX_REPLY {
        received.clear();
        return Err("KeePassXC's reply was too large.".into());
    }
    received.extend_from_slice(&buffer[..count as usize]);
    Ok(())
}

/// Takes the first complete JSON message from what has arrived. The pipe has no
/// framing, so messages are told apart by parsing.
fn take_message(received: &mut Vec<u8>) -> Option<Value> {
    if received.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    match crate::json::parse_first(received) {
        Ok((value, used)) => {
            received.drain(..used);
            Some(value)
        }
        Err(true) => None,
        Err(false) => {
            received.clear();
            None
        }
    }
}

fn decode_key(text: Option<&str>) -> Option<[u8; 32]> {
    base64_decode(text?)?.try_into().ok()
}

const BASE64_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding (RFC 4648), as keepassxc-browser uses.
fn base64_encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (index, byte)| {
            group | u32::from(*byte) << (16 - 8 * index)
        });
        for index in 0..4 {
            if index <= chunk.len() {
                let sextet = (group >> (18 - 6 * index)) & 63;
                text.push(char::from(BASE64_ALPHABET[sextet as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// Decodes standard padded base64; `None` for anything malformed.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let groups = text.len() / 4;
    for (number, quad) in text.chunks(4).enumerate() {
        let padding = quad.iter().rev().take_while(|&&c| c == b'=').count();
        if padding > 2 || (padding > 0 && number + 1 != groups) {
            return None;
        }
        let mut group = 0u32;
        for &c in &quad[..4 - padding] {
            let value = BASE64_ALPHABET.iter().position(|&a| a == c)?;
            group = group << 6 | value as u32;
        }
        group <<= 6 * padding as u32;
        let kept = 3 - padding;
        bytes.extend_from_slice(&group.to_be_bytes()[1..=kept]);
    }
    Some(bytes)
}

fn random<const N: usize>() -> [u8; N] {
    use windows::Win32::Security::Cryptography::{
        BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    };
    let mut bytes = [0u8; N];
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    // Without randomness the keys would be guessable; that must never go unnoticed.
    assert!(status.is_ok(), "Windows could not provide random bytes");
    bytes
}

fn pairing_path() -> PathBuf {
    state::config_path(PAIRING_FILE)
}

fn load_pairing() -> Option<Pairing> {
    let sealed = std::fs::read(pairing_path()).ok()?;
    let plain = dpapi(&sealed, false)?;
    let value = crate::json::parse(&plain)?;
    Some(Pairing {
        id: value["id"].as_str()?.to_owned(),
        key: value["key"].as_str()?.to_owned(),
    })
}

fn save_pairing(pairing: &Pairing) {
    let plain = json!({ "id": pairing.id, "key": pairing.key }).to_string();
    if let Some(sealed) = dpapi(plain.as_bytes(), true) {
        // Written beside it, then swapped in: a crash while writing cannot leave half a
        // pairing behind.
        let path = pairing_path();
        let temporary = path.with_extension("tmp");
        if std::fs::write(&temporary, sealed).is_ok() {
            let _ = std::fs::rename(&temporary, &path);
        }
    }
}

/// Encrypts or decrypts with the Windows user's key, so the pairing is useless to
/// anyone who copies the file to another account or PC.
pub(crate) fn dpapi(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let result = unsafe {
        if protect {
            CryptProtectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    result.ok()?;
    let bytes =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        let _ = LocalFree(Some(HLOCAL(output.pbData as _)));
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_replies_are_read_in_bounded_pieces() {
        use windows::Win32::System::Pipes::CreatePipe;
        let (mut reader, mut writer) = (HANDLE::default(), HANDLE::default());
        unsafe { CreatePipe(&mut reader, &mut writer, None, 1024 * 1024) }.unwrap();
        let send = |bytes: &[u8]| {
            let mut written = 0;
            unsafe { WriteFile(writer, Some(bytes), Some(&mut written), None) }.unwrap();
            assert_eq!(written as usize, bytes.len());
        };
        // A normal reply arrives whole.
        let mut received = Vec::new();
        send(br#"{"action":"test"}"#);
        read(reader, &mut received).unwrap();
        assert_eq!(received, br#"{"action":"test"}"#);
        // 200 KB waiting is taken 64 KB at a time.
        received.clear();
        send(&vec![b' '; 200 * 1024]);
        read(reader, &mut received).unwrap();
        assert_eq!(received.len(), 64 * 1024);
        while received.len() < 200 * 1024 {
            read(reader, &mut received).unwrap();
        }
        assert_eq!(received.len(), 200 * 1024);
        // Past the limit, the reply is dropped and refused.
        received = vec![b' '; MAX_REPLY - 10];
        send(&[b' '; 20]);
        assert!(read(reader, &mut received).is_err());
        assert!(received.is_empty());
        unsafe {
            let _ = CloseHandle(reader);
            let _ = CloseHandle(writer);
        }
    }

    #[test]
    fn base64_matches_rfc_4648() {
        let vectors = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, encoded) in vectors {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
            assert_eq!(base64_decode(encoded).as_deref(), Some(plain.as_bytes()));
        }
        let every_byte: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64_encode(&every_byte)), Some(every_byte));
        assert_eq!(base64_encode(&[0xfb, 0xff]), "+/8=");
        for malformed in [
            "Zm9", "Zg=a", "Z===", "Zg==Zg==", "Zm9v!A==", "Zm 9v", "====",
        ] {
            assert_eq!(base64_decode(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn nonces_increment_like_libsodium() {
        let mut nonce = [0u8; 24];
        nonce[0] = 0xFF;
        nonce[1] = 0x01;
        let next = incremented(nonce);
        assert_eq!((next[0], next[1]), (0x00, 0x02));
        assert_eq!(incremented([0xFF; 24]), [0u8; 24]);
    }

    #[test]
    fn messages_are_split_by_parsing() {
        let mut received = br#"{"a":1}{"b":"}{"}"#.to_vec();
        assert_eq!(take_message(&mut received), Some(json!({"a": 1})));
        assert_eq!(take_message(&mut received), Some(json!({"b": "}{"})));
        assert_eq!(take_message(&mut received), None);
        let mut partial = br#"{"a":"#.to_vec();
        assert_eq!(take_message(&mut partial), None);
        assert_eq!(partial.len(), 5);
    }

    #[test]
    fn x25519_matches_the_rfc_7748_test_vector() {
        // The plain (serial) curve code is used (see .cargo/config.toml); KeePassXC
        // must get the same keys any other X25519 implementation computes.
        let hex = |text: &str| -> [u8; 32] {
            std::array::from_fn(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap())
        };
        let alice = SecretKey::from(hex(
            "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a",
        ));
        assert_eq!(
            alice.public_key().as_bytes(),
            &hex("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
        );
    }

    #[test]
    fn sealed_messages_round_trip() {
        let ours = SecretKey::from(random::<32>());
        let theirs = SecretKey::from(random::<32>());
        let nonce = random::<24>();
        let sealed = SalsaBox::new(&theirs.public_key(), &ours)
            .encrypt((&nonce).into(), b"hello".as_slice())
            .unwrap();
        // NaCl's box layout: a 16-byte tag, then the message.
        assert_eq!(sealed.len(), 16 + 5);
        let plain = SalsaBox::new(&ours.public_key(), &theirs)
            .decrypt((&nonce).into(), sealed.as_slice())
            .unwrap();
        assert_eq!(plain, b"hello");
    }

    #[test]
    fn the_pairing_is_sealed_for_the_windows_user() {
        let sealed = dpapi(b"secret", true).unwrap();
        assert!(!sealed.windows(6).any(|part| part == b"secret"));
        assert_eq!(dpapi(&sealed, false).unwrap(), b"secret");
    }
}
