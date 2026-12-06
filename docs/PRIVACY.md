# Privacy model

Still's rule is simple: browsing state belongs to the current process and should be
gone when that process closes.

## Persisted

- the small internal `preferences.json` file.

Still is a portable exe: it installs nothing and registers nothing with Windows.

## Not intentionally persisted

History, visited URLs, cookies, cache, site storage, form data, download history,
session state, saved passwords, permissions, account data, and telemetry.

Live tab URLs and titles exist in memory while the app is open. WebView2 may write
temporary material to Still's dedicated profile while running. On a normal close
Still closes every view, waits for WebView2 to exit and deletes that profile;
abandoned profiles are removed before a later session starts.

## Enforced controls

- A fresh, temporary session profile shared by all content views. Still's own
  interface is native: there is no IPC endpoint, framework script or custom URL
  scheme for a page to reach.
- WebView2 crash dumps stay on the PC instead of being uploaded to Microsoft.
- Release builds ignore `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, which could
  otherwise open a remote debugging port.
- Strict WebView2 Tracking Prevention and a compact native blocker are on by
  default and may be switched off by the user.
- Outgoing third-party-cookie stripping is on by default and follows the ad/tracker blocking switch.
- Password autosave and general autofill disabled at generic and native layers.
- Browser extensions, separate popup windows, page developer tools, host objects,
  and page web messaging disabled. Downloads go to the Downloads folder and no
  download history is kept.
- With blocking on, YouTube video ads are removed from the player's data (YouTube
  serves them from its own servers, so the request blocker cannot stop them); any
  that still play are muted and skipped. Applies to tabs opened after the setting
  changes.
- With blocking on and Windows in dark mode, the first YouTube page of a session
  gets YouTube's own dark-theme cookie (`PREF=f6=40000000`, no identifier) before it
  is drawn, so it opens dark instead of flashing white. It is deleted with every other
  cookie when Still closes.
- Cookie banners are answered with "reject" where a plain reject button exists;
  "accept or pay" walls are left alone.
- Age gates that only ask visitors to declare their age (a "Yes, I'm 18" button or a
  birth-date form) are answered with 1 January 2000, and an empty country list in
  them with the United States. Mature-content notices such as Twitch's ("Start
  Watching") are accepted too. Sign-up forms and gates that need an account or an ID
  check are left alone.
- Every site is asked for US English (`Accept-Language: en-US`), the most common
  setting, whatever language Windows uses. Notification and location prompts are
  refused without asking.
- Only HTTP, HTTPS, and the blank document WebView2 starts popups with may navigate.
- No Still telemetry service or analytics dependency.
- Visual preferences are data, not executable code. They cannot disable
  clear-on-close, enable history/password storage, or enable telemetry.

## Limits

Still reduces local residue and common tracking. It does not make a user anonymous,
hide an IP address, replace Tor, stop fingerprinting, inspect TLS, or guarantee
every advertisement and tracker is blocked. Network providers, DNS services,
visited sites, the operating-system web runtime, and the configured search engine
(a local SearXNG instance by default, plus the engines it queries) retain their own
visibility and policies.

Third-party-cookie stripping covers outgoing subresource requests. It is not a
claim that every future WebView2 storage mechanism or site workaround is defeated.
The compact blocker intentionally trades broad filter-list coverage for predictable
startup and memory cost.

Deleting files cannot guarantee forensic erasure on every filesystem. A hostile
operating system, compromised WebView2 runtime, screen capture, malware, or an
untimely crash is outside the app boundary. The next launch removes stale profiles
but cannot prove physical-media erasure.

## Reporting a vulnerability

Do not place private data or a working exploit in a public issue. Follow the private
process in [SECURITY.md](../SECURITY.md).
