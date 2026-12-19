# Privacy model

Fermata's rule is simple: browsing state belongs to the current process and should be
gone when that process closes.

## Persisted

- the small internal `preferences.json` file;
- `keepassxc.bin`, only once Fermata has been paired with KeePassXC: the pairing name
  and key, encrypted for the Windows user (DPAPI). Deleting it just means approving
  Fermata in KeePassXC again;
- `devtools.json`, only once the developer tools have been used: their settings
  (such as the Welcome tab being off, layout and theme), copied from the session on
  close. Values that could name a site (breakpoints, history, searches, addresses)
  are never copied;
- `brands.json`: the browser's name and version numbers as sites are told them (see
  below), read on the first HTTPS page and kept until WebView2 updates. It holds
  nothing about the user or the sites visited;
- `ublock\`, only while blocking is on: uBlock Origin Lite as
  released by its author (about 47 MB unpacked). It holds no browsing data; the
  folder is deleted at the next start after the switch is turned off.

Fermata is a portable exe: it installs nothing, and registers nothing with Windows
unless it is made the default browser (see below).

## Not intentionally persisted

History, visited URLs, cookies, cache, site storage, form data, download history,
session state, saved passwords, permissions, account data, and telemetry.

## KeePassXC logins

`Ctrl+Shift+L` asks a running KeePassXC for the logins saved for the active page's
site and fills one in. Nothing happens until the shortcut is pressed, and Fermata keeps
no password: each press asks again.

- Fermata sends KeePassXC the page's real address, read from WebView2, never from the
  page. KeePassXC returns only logins saved for that site, so a lookalike site gets
  nothing. The fill script also checks the page is still on that site.
- Only the main page is filled, never frames from other sites.
- Messages are encrypted (NaCl crypto_box, the protocol KeePassXC's own browser
  extension uses) over KeePassXC's local pipe; nothing leaves the PC.
- KeePassXC asks before pairing with Fermata, and by default before giving a site's
  logins. A locked database shows KeePassXC's unlock dialog, and the login is filled
  once it is unlocked.
- Once filled, a password is in the page like any typed password, readable by that
  page's scripts.

Live tab URLs and titles exist in memory while the app is open. WebView2 may write
temporary material to Fermata's dedicated profile while running. On a normal close
Fermata closes every view, waits for WebView2 to exit and deletes that profile;
abandoned profiles are removed before a later session starts.

## Enforced controls

- A fresh, temporary session profile shared by all content views. Fermata's own
  interface is native: there is no IPC endpoint, framework script or custom URL
  scheme for a page to reach.
- WebView2 crash dumps stay on the PC instead of being uploaded to Microsoft.
- WebView2 does not contact Microsoft on start: its experiment service
  (`config.edge.skype.com`) and component updater (`edge.microsoft.com`) are off, and
  SmartScreen lookups too (see Limits). Built-in components such as the tracking prevention lists
  ship with WebView2 and update with it. Measured: opening a page contacts only that
  page's servers (and the DNS resolver below).
- "Play DRM-protected media (Widevine)" (Pages) is off by default, as in LibreWolf:
  the Widevine module is Google's closed-source code, and sites can tell it is there.
  Off, Spotify and most streaming sites will not play (Windows' own PlayReady still
  works where a site offers it). On, the engine's component updater runs again,
  because it is what registers the Widevine module WebView2 ships; it is pointed at
  an address on this PC where nothing listens, so it still never reaches an update
  server. The module runs in a sandboxed process of its own, only while a site plays
  protected media.
- DNS lookups are encrypted and go to Quad9 (`dns.quad9.net`, a non-profit that keeps
  no IP addresses) instead of the network's resolver, so the network provider does
  not see which sites are looked up. There is no fallback to unencrypted DNS. With
  "Fall back when a service is down" (on by default), Mullvad's encrypted resolver
  (`dns.mullvad.net`, no logs) takes over when Quad9 cannot be reached; off, only
  Quad9 is used. A setting; on by default. With it, connections also hide the site's name where the
  site supports it (Encrypted Client Hello), so the provider does not see it there
  either; measured on Cloudflare and tls-ech.dev.
- The network is not asked for a proxy. Windows' "Automatically detect settings"
  (on by default in Windows) lets the engine look for one on the network (WPAD), and
  on a shared network, such as a café's Wi-Fi, any machine there can answer and route
  the browsing through itself. Fermata reads Windows' proxy settings when the engine
  starts and passes on only a setup script or a proxy set by hand; with neither, no
  proxy is used. "Let the network pick a proxy (WPAD)" in Connection (off by default)
  follows Windows instead, for networks that need it, such as some companies'.
- HTTPS first: a plain-HTTP address is loaded over HTTPS. If that fails, or the page
  has not started loading within 3 seconds, it loads over HTTP and a notice says the
  site is not encrypted; that host then stays on HTTP until Fermata closes. Home-network
  addresses (`localhost`, private and link-local IPv4 and IPv6, `.local`) and addresses with their own port are
  left alone. An address typed without `https://` goes the same way. With strict
  HTTPS (a setting, on by default) a site without HTTPS is refused instead of
  loading unencrypted; the menu then offers **Allow {host} without HTTPS**, which
  adds the host to `plainHttpSites` in preferences.json (HTTPS is still tried
  first there).
- Sites are told Fermata is Microsoft Edge, which it is underneath: WebView2's extra
  "Microsoft Edge WebView2" brand is left out of the client hints (`Sec-CH-UA`
  headers and `navigator.userAgentData`, in pages, frames and workers), so Fermata is
  one of Edge's many users instead of a rare WebView2 app. Only the first page after
  a WebView2 update still carries it, while the brand list is read. Nothing else
  about the browser is disguised (see Limits).
- Tracking parameters (`utm_*`, `fbclid`, `gclid`, `msclkid` and similar) are removed
  from a page's address before it loads, so neither the site nor its scripts see them.
- No link-click pings (`<a ping>`), and no preloading or pre-resolving of pages that
  were not opened.
- Only sites open in a tab (awake or asleep) keep their cookies and storage. After a
  page loads or a tab closes, every other site's cookies are deleted, and the
  storage (local storage, IndexedDB, caches, service workers) of the sites this
  session used is cleared, including what frames from other sites (trackers
  embedded in a page) kept under that page's site. A site counts as open while a
  tab shows it, and also while a tab went through it on the way to its page since
  an address was last chosen in Fermata (typed, or opened from bookmarks or history).
  Sign-ins that run through other sites (Jira through `id.atlassian.com` and a
  company sign-in page, or "Sign in with Google") so keep working, and those sites
  are forgotten once the tab closes or goes to a new address. That also covers
  sites a page only passed through, such as a tracker that redirects to the real
  page to set its own cookie on the way ("bounce tracking"), at the latest when the
  tab closes. A setting; on by default.
- Downloaded files keep Windows' "from the internet" marker but not the address of
  the page and file they came from, which Windows otherwise stores with each file.
- Release builds ignore `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, which could
  otherwise open a remote debugging port.
- Blocking is three switches in the Privacy menu, all on by default.
  "Block trackers & third-party cookies" turns on Strict WebView2 Tracking Prevention
  and blocks third-party cookies (changing it restarts the engine, which reads the
  cookie setting at start). "Block ads (uBlock Origin Lite)" blocks ads with
  uBlock Origin Lite: its filter lists (uBlock filters, EasyList, EasyPrivacy, Peter
  Lowe's list, the badware and malware-site lists, and the cookie-notice list) also
  strip YouTube's video ads from the player's data. Fermata downloads one pinned version
  from the official `uBlockOrigin/uBOL-home` GitHub release with Windows' own
  `curl.exe`, refuses it unless its SHA-256 matches the one built into Fermata, and
  unpacks it. Its rules run inside the engine; its script wakes only to set them up.
  It costs about 30 MB of memory once idle. Isolated tabs are InPrivate, where the
  engine runs no extensions, so only tracking prevention and the cookie block work
  there (with their switch on). Until the first download finishes, pages load without ad blocking. Full
  uBlock Origin needs Manifest V2, which current Chromium no longer runs.
  **Turn off blocking on this site** (in the menu, for the active page's site) is for
  a site the blocking breaks: uBlock Origin Lite stops filtering it and the page
  reloads; tracking prevention and the cookie block stay. The site is saved in
  `unblockedSites` in preferences.json and handed to uBlock Origin Lite at every
  start, as it keeps its own settings in the session profile, deleted on close. Lite
  takes this only from its own pages, so a hidden view opens one of its files (its
  licence, which runs nothing), sends the message Lite's popup would, and closes.
- Third-party cookies are blocked by the engine (not stored, not sent, not readable
  in frames from other sites).
- JavaScript can be switched off in the settings menu; pages then load without
  running their scripts.
- An isolated tab (`Ctrl+Shift+N`) uses an in-private engine profile of its own: its
  cookies and storage are kept only in memory, are not shared with other tabs, and
  are gone when its last tab closes. Its pages are not added to the session history.
- Calls and live video (WebRTC) always use only the network route Windows uses, so
  with a VPN on they cannot reveal the real IP address through another one.
- Pages may start sound or open pop-ups only after the user clicks or types in them.
  Fermata's own scripts run without counting as a user action (WebView2's usual way of
  running them would), so a page never gets that permission from Fermata. Muted video
  still plays by itself, and Fermata's own play control counts as the user acting.
- **Keep this site signed in** (in the menu, for the active page's site): closing
  Fermata normally signs out of everything, since the whole profile is deleted. For the
  sites chosen, the lasting cookies (what a "remember me" sign-in sets) are kept in
  `signed-in.bin` next to `preferences.json`, encrypted for the Windows user (DPAPI),
  so they are useless copied to another account or PC. They are put back when the
  engine first starts, and their cookies are not forgotten while Fermata runs. The
  local storage of the kept sites' pages is kept the same way (up to 1 MB per site,
  without single items over 128 KB), since some sites keep their sign-in there
  (Discord): a script puts it back before the site's own scripts run, once per run,
  so signing out stays signed out. Cookies that end with the session and other site
  storage (databases, caches) are not kept. The file is written after a page of a
  kept site loads, before one goes to sleep in the background, on switching from
  Fermata to another app (at most once a minute, since sites such as Google renew
  their sign-in cookies in the background), and when Fermata closes (from every kept
  page open); it is deleted once nothing is kept.
  Isolated tabs never use it.
- Bookmarks are kept in `bookmarks.txt` next to `preferences.json`, as plain text
  (address and title). The downloads list (`Ctrl+J`) is kept only in memory, like
  the history.
- So a crash does not lose the open tabs, their addresses and titles (not isolated
  tabs') are kept in `tabs.txt` in the temporary session profile, which closing
  Fermata deletes with the rest of it. After a crash, the next start reads it, offers
  the tabs back and deletes the old profile.
- **Set as default browser…** writes the entries Windows needs for a browser under
  `HKEY_CURRENT_USER` (`Software\Classes\FermataURL`,
  `Software\Clients\StartMenuInternet\Fermata` and a `Fermata` value in
  `Software\RegisteredApplications`), pointing at that copy of `Fermata.exe`, and opens
  Windows' Default apps page, where the choice is made. Nothing is written before
  that; **Remove Fermata from Windows' browsers** deletes all of it. A link from
  another app opens in the Fermata already running, in its active tab if that is a
  new, empty one, else in a new tab (only http and https addresses are accepted).
- With "No referrer to other sites" (a setting, off by default) pages send their
  address only to their own site: links, frames, images and requests to other sites
  carry no `Referer`, and the next site sees no `document.referrer`. Without it they
  get only the site (`https://site.com/`), never the page. YouTube's embedded player
  refuses to play without knowing the site it is on (error 153), so its frames keep
  the usual policy. A page that sets its own referrer policy overrides it, and some
  logins, payment pages and image hosts that check the referrer fail with it on.
  Applies to tabs opened after the setting changes.
- The picture-in-picture player reads what a page plays (the "now playing" details a
  page gives the system's media controls, and the player's time) through the
  engine's own protocol, not a page script. To offer previous, next and seeking, a
  small script notes which of those actions the page handles; Fermata asks it through
  an event whose name is random and new every session, and it adds nothing the page
  can call. The player downloads nothing (no artwork).
- Password autosave and general autofill disabled at generic and native layers.
- Browser extensions (other than uBlock Origin Lite, while blocking is on), separate
  popup windows, page developer tools, host objects, and page web messaging disabled. Downloads go to the Downloads folder and no
  download history is kept.
- Every download asks first ("Save notes.pdf from site.com?"), so a site cannot save
  a file without a yes. For programs, scripts, installers, shortcuts and disk images
  the question warns that the file can change the PC, and "No" is the default answer.
- The first YouTube page of a session
  gets YouTube's own dark-theme cookie (`PREF=f6=40000000`, no identifier) before it
  is drawn, so it opens dark instead of flashing white. It is deleted with every other
  cookie when Fermata closes.
- With "Refuse and hide cookie banners" on (the default), cookie banners are answered
  with "reject" in every tab, isolated ones included.
  Banners from the common consent services (OneTrust, Cookiebot, Didomi,
  Usercentrics) are refused through the service's own documented call, the same as
  its "reject all" or saving with nothing ticked, so a refusal kept in a submenu is
  reached too; only a banner not yet answered is refused, so a choice made on the
  site stays. Other banners are answered where a plain reject control exists (a
  button, or a clickable label inside the banner, in English). "Accept or pay" walls
  are left alone. While ads are blocked too, uBlock Origin
  Lite's "EasyList/uBO – Cookie Notices" list, which Fermata turns on (and off with
  the switch), also hides
  banners the script does not answer and blocks the scripts behind many of them
  (not in isolated tabs, where the engine runs no extensions).
- Updates are looked for only when asked (**Check for updates** in the settings
  menu). Windows' own `curl.exe` asks GitHub's API for the newest release of
  `nightmaredotdev/fermata-browser`, so GitHub sees the address the request comes
  from, as any site would; nothing else is sent. If it is newer, Fermata asks before
  downloading its zip, refuses it unless its SHA-256 matches the one GitHub lists for
  it, unpacks it with Windows' `tar.exe` into `%APPDATA%\Fermata\update`, and puts
  its `Fermata.exe` in place of the running one (renamed `*-old.exe` and deleted at
  the next start). The release is not digitally signed, so the checksum only shows
  the download arrived as GitHub has it.
- Extensions of your own (see SHORTCUTS.md) are loaded from
  `%APPDATA%\Fermata\extensions` as they are: Fermata does not check them, so an
  extension can read and change every page it asks for. Put in only extensions you
  trust. They run in the main profile only, never in isolated tabs, and their
  settings and storage go with the session profile when Fermata closes.
- Going back after a tab slept uses the pages Fermata remembers for that tab, kept in
  memory only and gone when the tab or Fermata closes. For the mouse's back button, a
  one-line listener runs in a separate script world the page cannot see or reach; it
  holds only the previous address and acts only when the page has no history of its
  own.
- Every site is asked for US English (`Accept-Language: en-US`), the most common
  setting, whatever language Windows uses.
- Permissions chosen in the settings menu ("Refuse without asking") are refused
  silently. For the others Fermata asks ("Allow meet.google.com to use your camera?",
  No by default) and remembers the answer for that site in `sitePermissions` in
  preferences.json. Isolated tabs always ask, as answers from ordinary tabs do not
  carry over, and their answers are not remembered. The menu's
  **Site exceptions** lists every remembered answer, HTTPS exception, site kept
  signed in and site with blocking off; choosing one undoes it.
- A site, for these answers, kept sign-ins and exceptions, is the address's registered
  name (`mail.example.co.uk` counts as `example.co.uk`). On common hosts that give each
  user a subdomain (`github.io`, `pages.dev`, `netlify.app`, `vercel.app`,
  `blogspot.com` and a few more), each subdomain is a site of its own. Fermata carries a
  short list of these, not the full Public Suffix List, so a less common shared host
  still counts as one site.
  By default location, notifications, reading the clipboard, installed fonts,
  screen layout (several screens) and motion sensors are refused (the last three
  are mostly used to fingerprint); camera, microphone, files and several downloads
  at once are asked for. With clipboard reading refused a page's own "Paste" button
  does nothing; `Ctrl+V` still works.
- "Clear copies after 10 seconds" (Privacy, off by default) clears copies from the
  clipboard after 10 seconds, as KeePassXC does with passwords, and when Fermata closes, unless something else was copied since. That
  covers addresses copied from the address bar and text copied in pages (`Ctrl+C`,
  right-click Copy and sites' own "Copy" buttons).
- Copies are kept out of Windows' clipboard history (`Win+V`), cloud clipboard sync
  and clipboard manager apps: Fermata writes them marked with Windows' exclusion
  formats, so Windows never records them. That covers the address bar, `Ctrl+C` (and
  `Ctrl+Insert`) in pages, including text fields and copies a page rewrites, and the
  menu's Copy, Copy link, Copy image link and Copy image. A script in a separate
  "isolated world", which pages cannot see or reach, cancels the engine's copy and
  keeps it for Fermata; Fermata reads images from what the page already loaded (no new
  download) and, once Copy image is chosen, decodes them with Windows' own image
  decoders. An image larger than 40 megapixels is not copied (a toast says so), so one
  copy cannot take hundreds of MB. Copies the engine
  still writes (a site's own copy button, a cut, an image Windows cannot decode such
  as SVG) are recorded by Windows at once, so Fermata takes them over: it deletes the
  entry and puts the copy back marked, within milliseconds; in those milliseconds
  cloud sync, if set to sync automatically, could send it. Sites' copy buttons are
  left to the engine on purpose: catching them would mean changing functions pages
  can inspect, which would make Fermata easier to fingerprint. Copies keep only what was
  copied: Chromium's page address is left out (an image's own address stays with
  "Copy image", as in other browsers).
- So that a tab holding text you typed is never unloaded in the background, a script
  in the same isolated world notes which text fields you typed into. When the tab is
  hidden Fermata asks it whether any still holds typed text, and where the page is
  scrolled (to scroll back there if the tab sleeps); the text itself is never read
  out of the page. Where its video had got to is read the same way, through the
  engine, when the tab sleeps.
- "Hide from screenshots and screen sharing" (a setting, off by default) leaves
  Fermata's window, page included, out of screenshots, recordings and screen sharing,
  so sharing the whole screen does not show it. Fermata's own screenshots then miss it
  too.
- Developer tools open only with the `F12` shortcut. Pages cannot open them, and the
  right-click "Inspect" item and `Ctrl+Shift+I` stay off. Some optional DevTools
  panels (such as the Welcome tab) load from Microsoft; turned off once, they stay
  off, since DevTools settings are kept between sessions.
- Only HTTP, HTTPS, and the blank document WebView2 starts popups with may navigate.
- No Fermata telemetry service or analytics dependency.
- Preferences are data, not code. No setting keeps the session, history or passwords,
  or sends telemetry: Fermata has none of those to switch on.

## Limits

Fermata reduces local residue and common tracking. It does not make a user anonymous,
hide an IP address, replace Tor, stop fingerprinting, inspect TLS, or guarantee
every advertisement and tracker is blocked. Network providers, DNS services,
visited sites, the operating-system web runtime, and the configured search engine
(DuckDuckGo by default) retain their own
visibility and policies.

Fingerprinting is not faked by default: a browser that reports false values
(screen, fonts, graphics, time zone) is rarer, not harder to recognise, and breaks
sites. "Resist fingerprinting" (off by default) changes only two values that are
common anyway: pages, frames from other sites and workers are told the time zone is
UTC and the PC has 4 processor cores. The engine itself reports them (each frame is
held back until it is set up), so no page script can tell. Sites then show times in
UTC. Language is always US English. Test sites
such as EFF's Cover Your Tracks will call Fermata's fingerprint (nearly) unique, as
they do for almost every ordinary browser; its graphics-card values give the most
away.

Microsoft Defender SmartScreen is off in the engine. On, it checks the pages and
downloads a user opens with Microsoft's service, the kind of contact with a third
party Fermata exists to avoid, so Fermata shows no SmartScreen warning for a phishing
or malware site. What remains: with "Block ads" on, uBlock Origin Lite's badware and
malware-site lists block known bad sites, on the PC, without asking anyone; every
download asks first, with "No" the default for programs; and every download is marked
as coming from the internet, so Windows' own SmartScreen and Microsoft Defender still
check a downloaded program when it is opened, if they are on in Windows Security.

Third-party cookie blocking is Chromium's own; third-party storage is already
partitioned per site by WebView2. It is not a claim that every future storage
mechanism or site workaround (such as redirect "bounce" tracking) is defeated.
Forgetting sites does not clear the HTTP cache, which WebView2 already keeps apart
per site and deletes when Fermata closes.

Deleting files cannot guarantee forensic erasure on every filesystem. A hostile
operating system, compromised WebView2 runtime, screen capture, malware, or an
untimely crash is outside the app boundary. When Windows signs out, restarts or shuts
down, Fermata closes as usual and removes its profile before it is ended (it then
does not offer the tabs again, as after any normal close). The next launch removes
stale profiles but cannot prove physical-media erasure.

## Reporting a vulnerability

Do not place private data or a working exploit in a public issue. Follow the private
process in [SECURITY.md](../SECURITY.md).
