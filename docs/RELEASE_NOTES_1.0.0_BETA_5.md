# Still 1.0.0 Beta 5

Beta 5 is about privacy: less for your network, sites and other apps to learn, and a
shorter settings menu that keeps only what can break a site.

## What changed

- **Encrypted DNS:** lookups go encrypted to Quad9 instead of your network's
  resolver, so your provider no longer sees which sites you look up (on by default).
- **HTTPS first:** plain-HTTP addresses load over HTTPS, falling back with a notice
  when a site has no HTTPS. **Strict HTTPS** (off by default) refuses such sites
  instead.
- **Sites you close are forgotten:** cookies and storage (local storage, IndexedDB,
  caches, service workers) of sites not open in any tab are deleted. This also stops
  redirect ("bounce") tracking.
- **Tracking parameters** (`utm_*`, `fbclid`, `gclid`, ...) are removed before a page
  loads; link pings and preloading of pages you did not open are off.
- **Sites see Microsoft Edge**, not the rarer "Edge WebView2" embedded app.
- **WebRTC uses the main route only** (on by default), so with a VPN on, calls cannot
  reveal your real IP address through another network route.
- **No referrer to other sites** (off by default).
- **Permissions:** location, notifications, reading the clipboard, installed fonts,
  screen layout and motion sensors are refused without asking; camera, microphone,
  files and several downloads at once are asked for. Change them under **Refuse
  without asking** in the settings menu.
- **Downloads ask first** ("Save notes.pdf from site.com?"). For programs, scripts
  and installers the question warns that the file can change the PC, and "No" is the
  default answer.
- **Copies are cleared after 10 seconds**, as KeePassXC does, and when Still closes.
  Address-bar copies never reach Windows' clipboard history or cloud sync; page
  copies are deleted from clipboard history the moment Windows records them.
- **Hide from screenshots and screen sharing** (off by default) leaves Still's window,
  page included, out of captures.
- **Developer tools** open with `F12`; pages still cannot open them.
- **No contact with Microsoft on start:** WebView2's experiments and component
  updater are off.
- **Settings menu:** only switches that can break a site or a feature are left. The
  theme is fixed dark (sites are told so; test a site's light design with the
  developer tools' Rendering panel), webpage motion is always reduced, and every
  download asks first.
- Pages are no longer forced into dark colours, which made text unreadable on some
  sites.

`Still.exe` is 0.55 MB (was 0.67 MB).

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue.

## Checksums

- `Still-1.0.0-beta.5-Windows-x64-portable.zip` — SHA-256: `DA993D827B377765922D5EE96FB6B388CF25DB004252480E9C0A9DEE48CF95C7`
- `Still.exe` — SHA-256: `215E19481FABD54538F8B4FBF304E02810735F8CE5DF00905024E9B9BE7EB4A7`
