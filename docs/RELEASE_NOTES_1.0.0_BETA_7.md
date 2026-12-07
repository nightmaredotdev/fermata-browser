# Still 1.0.0 Beta 7

Beta 7 adds picture-in-picture for whole pages, sound controls, isolated tabs, a
`Ctrl+Tab` list, find, a session history and notes, and makes Still work without a
self-hosted search engine.

## What changed

- **Picture-in-picture:** `Ctrl+Alt+P` (or dragging a tab out of the window) moves
  the page into a small always-on-top window that keeps playing and stays live. Its
  strip shows the tab like the active one; drag it to move, drag the edges to
  resize, double-click (or `Ctrl+Alt+P`) to bring the page back, middle-click to
  close it. The tab leaves the strip while it is there.
  - Made short while its page has sound, the window becomes a **player**: play or
    pause, a volume slider, and the level, which mutes when clicked.
  - `Ctrl+Enter` in the address box opens what you typed in picture-in-picture, as a
    quick look that leaves your page as it is.
- **Sound controls:** a tab playing sound shows two small bars after its dot. Click
  the dot to pause (it shrinks) or play, the small bar for 10% quieter, the big bar
  for 10% louder; right-click or `Ctrl+Alt+M` mutes. They answer within a few
  milliseconds, even with players that sites keep out of the page.
- **Music keeps playing** when you switch away from its tab, and that tab stays
  awake while it plays (and for a minute after, so a pause between songs does not
  end it).
- **Isolated tabs:** `Ctrl+Shift+N` opens a tab with its own cookie jar, like a
  private window: logged out everywhere, kept only in memory, gone when its last tab
  closes, and left out of the history. A ring around its dot marks it.
- **`Ctrl+Tab` list:** held, it shows the tabs in strip order over the page; tabs in
  between are skipped without loading. A quick press still switches at once.
- **Find in the page:** `Ctrl+F` turns the address box into a find field, with the
  match count at its end.
- **Session history:** `Ctrl+H` searches the pages visited since Still started (in
  memory only, at most 200).
- **Notes:** `Ctrl+Alt+N` opens a small text panel for jotting things down. The
  text lasts until Still closes and is never written to disk.
- **Fallbacks** (a new setting, on by default): if your search engine cannot be
  reached, the search opens on DuckDuckGo's page without scripts instead, and an
  unreachable Quad9 hands DNS to Mullvad's encrypted resolver. Turn it off to only
  ever use what is configured.
- **Right-click menu on pages** can be switched off in the settings menu.
- YouTube's "feed nudge" card is hidden.
- The double-press split shortcut and `Ctrl+Alt+Shift+Backspace` are gone: spanning
  is done with the mouse, and popping a page out by double-clicking its tab. Old
  `preferences.json` files that still name them keep working.
- The base64 library is replaced by a few lines of Still's own (checked against the
  RFC 4648 vectors), and the built-in lists are packed tighter.

`Still.exe` is 0.65 MB (was 0.61 MB).

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue.

## Checksums

- `Still-1.0.0-beta.7-Windows-x64-portable.zip` — SHA-256: `8EE467C02FD9B0A69BBE7D077710CBFC5962C0F52F20CA1AB44C920CD792E4F3`
- `Still.exe` — SHA-256: `A517070FC751F292B2C4B11DEAC9B87A44772055E05432D03777734B7E1D9D0F`
