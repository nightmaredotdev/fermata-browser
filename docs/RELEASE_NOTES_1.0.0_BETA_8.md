# Still 1.0.0 Beta 8

Beta 8 makes uBlock Origin Lite Still's ad blocker, adds bookmarks, site exceptions,
address box suggestions and a fuller picture-in-picture player, and lets Still be
the default browser.

## What changed

- **uBlock Origin Lite** is the ad and tracker blocker, inside the existing blocking
  setting (with strict tracking prevention and third-party cookies blocked). Still
  downloads one pinned version, checks its SHA-256 and keeps it next to
  `preferences.json`; turning blocking off removes it. The old built-in list and
  page clean-up script are gone.
- **Bookmarks:** `Ctrl+D` bookmarks the page (or removes it), `Ctrl+B` searches
  them, and **Import bookmarks…** in the menu reads a file exported from any other
  browser. They are kept in `bookmarks.txt`, one address and title per line.
- **Downloads list:** `Ctrl+J` searches this session's downloads; `Enter` opens the
  file, `Shift+Enter` shows it in its folder.
- **Suggestions:** typing in the address box suggests up to six pages from your
  bookmarks and this session's history. `Enter` still opens what you typed; `Down`
  picks a suggestion. Nothing is sent anywhere.
- **Site exceptions:**
  - **Keep this site signed in** keeps a site's cookies when Still closes.
  - **Allow this site without HTTPS** appears when strict HTTPS refused a page.
  - **Per-site permissions:** a site asking for the camera, location and the like
    is asked about once, and the answer is remembered.
  - The menu lists every exception; choosing one undoes it.
- **Resist fingerprinting** (a new setting, off by default): pages, their frames and
  workers see the same time zone (UTC) and core count as everyone else.
- **Search:** DuckDuckGo, Brave Search, Startpage, Mullvad Leta or Mojeek, and a
  **self-hosted engine first** toggle (such as SearXNG) that falls back to the chosen
  engine when it cannot be reached.
- **Picture-in-picture player:** made short while it plays, the window shows the
  track title in its strip, the artist and site, a progress bar you can click or
  drag to seek, previous / play-pause / next (when the site offers them), and the
  volume. Play and pause follow what the page itself does.
- **Set as default browser…** in the menu.
- **Tabs shrink** as more open, down to their dot and a few letters, before the
  strip scrolls. `Ctrl+Shift+C` copies the page's address.
- Pages show white after loading instead of keeping the dark start color (sites with
  their own dark theme stay dark). A setting changed from its default shows a `•`.

`Still.exe` is 0.75 MB (was 0.65 MB).

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue.

## Checksums

- `Still-1.0.0-beta.8-Windows-x64-portable.zip` — SHA-256: `4C3EA7F366D423057A4BC67CDF3ADE05347E3CFF455895FD96D0D88F9054D1A1`
- `Still.exe` — SHA-256: `B44F3E4D1B85BC8A84485E05229F396A2B10035485380DCABF68030802439ABF`
