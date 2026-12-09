# Still 1.0.0 Beta 9

Beta 9 adds link previews and tab reordering, keeps back history working after a tab
sleeps, fixes pages that stayed blank (YouTube, Wikipedia), and uses much less RAM
for pages kept in the background.

## What changed

- **Link previews:** `Shift+click` a link to open it in a panel over the page, which
  dims behind it; no tab is added. `Escape`, a click on the dimmed page or a
  middle-click on the panel's strip closes it; double-clicking the strip keeps it as
  a tab.
- **Back and forward** keep working after a tab slept: each tab remembers its last 50
  pages. `Alt+←` / `Alt+→`, the keyboard's back and forward keys and the mouse's side
  buttons all work.
- **Links opened in a new tab** load at once in the background, ready when you open
  them, without counting towards **Tabs kept in RAM**.
- **Tabs can be dragged** along the strip to reorder them. A tab dragged out of the
  window becomes picture-in-picture as soon as it leaves and follows the pointer;
  bring it back over the window before letting go to return it.
- **Loading line:** a thin line along the bottom of the top bar shows the page
  loading.
- **Settings in groups:** Search engine, Privacy, Connection, Pages and Performance.
- **Fixed:** typing some addresses (youtube.com, Wikipedia pages) could leave a blank
  page until the tab was reloaded.
- **Cookie banners** whose reject option is a clickable label (awwwards.com and
  others) are now rejected too.
- The page menu no longer shows a "More tools" submenu holding a single item.
- **Less RAM** (measured in [RAM.md](RAM.md)):
  - Background pages with nothing to do are frozen until shown: five busy sites in
    background tabs went from about 1,380 MB to 430 MB of RAM in use.
  - Hidden pages that keep running (music in the background, the picture-in-picture
    page while its player shows) are asked to use as little memory as they can.
  - The disk cache is capped at 64 MB, and the engine runs in Windows' efficiency mode
    while Still is minimized and nothing plays (Windows 11 and laptops).
- **Smaller:** the standard library is now built with Still for size. `Still.exe` is
  0.58 MB (was 0.75 MB).

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue.

## Checksums

- `Still-1.0.0-beta.9-Windows-x64-portable.zip` — SHA-256: `18E49734E5454D6D0FD22FADDB2037982E0FE0B196ED2A8326D9D1122AAB963F`
- `Still.exe` — SHA-256: `974DD4FA8D4171AC371608D4842E63B8826C670D05C20981C643E800A47E6F92`
