# Still 1.0.0 Beta 6

Beta 6 adds split view: up to four tabs on screen at once, controlled from both the
keyboard and the mouse, without using more of your **Tabs kept in RAM**.

## What changed

- **Split view:** up to four tabs share the page area: side by side, one above the
  other, or any mix (a 2×2 grid, four in a row, one large page beside two small
  ones).
  - `Ctrl+Alt+\` splits with the tab to the right, side by side; `Ctrl+Alt+/` puts
    it below. Add `Shift` for the tab to the left. With no such tab, nothing happens.
  - Press a split shortcut twice quickly to stretch the new page along the whole
    edge (from A|B, `Ctrl+Alt+/` twice puts it under both).
  - `Ctrl+Alt+Enter` swaps the page with what shares its line; `Ctrl+Alt+Shift+Enter`
    turns that split (side by side ↔ stacked).
  - `Ctrl+Alt+Backspace` takes the page out and keeps you on the split;
    `Ctrl+Alt+Shift+Backspace` (or double-clicking its tab) pops it out and shows it
    alone.
  - **With the mouse:** drag a tab onto a page to split it (a gray preview shows
    where it goes). Drop it in the middle of a page to swap the two, on the outer
    edge of the page area to span that edge, or back on the tab strip to take it
    out. Drag the line between pages to resize; drag it to an edge to close that
    side.
  - The page you click or type in is the active one: the address box, zoom and
    shortcuts apply to it, and it has a thin light frame.
  - A split's tabs sit together in the strip inside an outlined plate.
  - A split counts as **one** tab towards **Tabs kept in RAM**, so every page in it
    stays live with the default of 1; off screen, its pages sleep together.
- **Zoom level shows** at the end of the address box whenever it is not 100%. Each
  tab keeps its own zoom, even after it sleeps. `Ctrl+0` now resets it.
- Every split action is a shortcut you can change in `preferences.json`; on layouts
  that type characters with AltGr (such as Spanish), those characters keep working.

`Still.exe` is 0.61 MB (was 0.55 MB).

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue.

## Checksums

- `Still-1.0.0-beta.6-Windows-x64-portable.zip` — SHA-256: `03B51E3547DF410E0571211983B531A41FAF2BF84A64F54DBF5DF0F93FF2FBEE`
- `Still.exe` — SHA-256: `F386B343214327813B67B34E3130532AB0A36AD24E246CF3F79CFCF4E40FE9C3`
