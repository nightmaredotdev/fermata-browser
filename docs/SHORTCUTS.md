# Shortcuts and controls

The top bar has only a settings icon and three window controls (minimize,
maximize, close, as gray rings) on the right. Everything else is a shortcut or a
mouse gesture. Shortcuts work whether
focus is in the address bar or inside a web page. In a combo, `+` only joins the
keys: `Ctrl+,` means hold Ctrl and press the comma key.

## Keyboard

| Action | Default |
|---|---|
| Focus the address bar | `Ctrl+L` |
| New tab | `Ctrl+T` |
| New isolated tab (its own cookie jar, like a private window) | `Ctrl+Shift+N` |
| Close the active tab | `Ctrl+W` |
| Next tab / previous tab (a list shows while `Ctrl` is held) | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Find in the page (in the address box) | `Ctrl+F`; `Enter` / `Shift+Enter` next / previous (or click / Shift+click the count, or scroll over it), `Escape` ends |
| Search the pages visited since Fermata started | `Ctrl+H`; arrows and `Enter` open one, `Escape` ends |
| Bookmark the page, or remove its bookmark | `Ctrl+D` |
| Search the bookmarks | `Ctrl+B`; arrows and `Enter` open one, `Shift+Delete` removes it |
| Search this session's downloads | `Ctrl+J`; `Enter` opens the file, `Shift+Enter` shows it in its folder |
| Copy the page's address | `Ctrl+Shift+C` |
| Back / forward | `Alt+←` / `Alt+→`, or the keyboard's back / forward keys |
| Open the typed address or search in picture-in-picture | `Ctrl+Enter` in the address box |
| Mute / unmute the tab | `Ctrl+Alt+M` |
| Show / hide the notes | `Ctrl+Alt+N`; `Escape` hides them |
| Reopen the last closed tab where it was on the strip (up to 10, kept only in memory); after a crash, before any tab is closed, the tabs from last time | `Ctrl+Shift+T` |
| Duplicate the tab: its page again in a new tab beside it (an isolated tab's copy stays in its isolation) | `Ctrl+Shift+K` |
| Fill a login from KeePassXC (press again for the site's next login) | `Ctrl+Shift+L` |
| Open the page's developer tools in their own window | `F12` |
| Zoom the page in / out / back to 100% | `Ctrl+plus` / `Ctrl+minus` / `Ctrl+0` |
| Swap the page with what shares its line in a split | `Ctrl+Alt+Enter` |
| Turn that split: side by side ↔ one above the other | `Ctrl+Alt+Shift+Enter` |
| Take the page out of a split, staying on the split | `Ctrl+Alt+Backspace` |
| Move the page to picture-in-picture, or bring it back and show it | `Ctrl+Alt+P` |
| Put the picture-in-picture page back on the tab strip without showing it | `Ctrl+Alt+Shift+P` |
| Picture-in-picture overlay: see-through, clicks pass through, or back | `Ctrl+Alt+O` |
| Open the settings menu | `Ctrl+,` (Ctrl + comma); `Escape` closes it |
| Leave the address bar | `Escape` (restores the page address) or `Enter` (navigates) |
| Minimize / maximize / close the window | `Win+↓` / `Win+↑` / `Alt+F4` |

Back from the first page opened in a new, empty tab (typed, searched or picked
there) empties the tab again, and Forward opens it again, with the pages after it;
the mouse's back and forward buttons do the same. Back and Forward also go on after a
tab slept and woke, which ends the engine's own history.

Closing the active tab shows the tab used before it (the split's other page, in a
split), not the one beside it. The page's right-click menu on an image also has
**Open image in new tab**, which opens it in the background, as a link opened in a
new tab. Closing the last remaining tab closes Fermata, like closing the window; a page cannot
close it by itself. Closing Fermata always clears browsing data. After `Alt+Tab`, keyboard focus returns to the active page.

## Split view

Up to four tabs can share the page area: side by side, one above the other, or any
mix (a 2×2 grid, four in a row, one large page beside two small ones).

- **Alt+click a tab** to put it to the right of the active page, as in Firefox;
  **Alt+right-click** puts it below; add `Ctrl` (**Ctrl+Alt+click**,
  **Ctrl+Alt+right-click**) for left and above. In a split, the active page is the one with the
  frame (click a page first to choose it), and a tab already in the split moves
  there. The pages in that row (or column) then share it equally: Alt+click two tabs
  for three equal pages. If the active page shares its line the other way, it is cut
  in half instead. With four pages on screen, or pages that would be narrower than
  300 px, a toast says so instead.
- The page you last clicked or typed in is the active tab: the address box, `Enter`,
  zoom and shortcuts all apply to it.
- In the tab strip, a split's tabs sit next to each other in their order on screen,
  inside one outlined plate. The plate is filled while the split is on screen and
  only outlined while another tab is shown.
- `Ctrl+Alt+Enter` swaps the active page with what shares its line: the other page,
  or the group of pages on the other side. Press it again to swap back.
  `Ctrl+Alt+Shift+Enter` turns that same split: side by side becomes one above the
  other, and back.
- `Ctrl+Alt+Backspace` takes the active page out and keeps you on the split; the other
  pages of its row (or column) share its space, keeping their proportions (three
  equal pages become two halves), and the tab stays open in the strip. Closing a tab
  does the same. Double-clicking a split tab pops the page out and shows it alone; the
  rest stay a split.
- Hovering a split tab shows the move cursor: it can be dragged onto the pages.
- The focused page of a split has a thin light frame around it.
- Dropping a tab on the **line** between two pages puts it there, and that row (or
  column) is shared equally again. Dropping it on a page's edge cuts that page in
  half instead.
- Dropping a tab on the **outer edge** of the page area puts it along that whole
  edge, beside every page, also with equal shares: from A|B, the right edge gives
  three equal columns, the bottom edge puts it under both, at half the height.
- Tabs already on screen can be dropped in all these places too: they move there,
  and the pages they leave share their space.
- Dragging a line close to an edge closes the side it squeezes.
- Dropping a tab in the **middle** of a page (the preview covers the whole page)
  swaps the two; a tab that was not on screen takes that page's place instead, and
  the page's tab leaves the split.
- Dragging a split tab out of its group and dropping it on the tab strip takes it
  out of the split, keeping you on the split; dropped on another tab, it takes that
  tab's place.
- Switching to a tab outside the split shows that tab alone; switching back to any
  of its tabs shows the split again.
- A split counts as one tab towards **Tabs kept in RAM**, so every page in it stays
  live with the default of 1, and off screen they sleep together. When memory runs
  low, only tabs off screen are unloaded.
- A video going fullscreen fills the screen alone; leaving fullscreen shows the split
  again.

## Switching, finding and history

- **`Ctrl+Tab`** goes through the tabs in strip order. Held, a list of the tabs
  appears over the page; each `Tab` (or `Shift+Tab`) marks the next or previous one,
  and releasing `Ctrl` switches to it, so the tabs in between are never loaded. A
  quick press switches at once, without the list. A split is one row. The
  picture-in-picture tab is the last row: choosing it puts the keyboard in its page
  where it is (so `Space` pauses a video), and `Ctrl+Tab` there comes back to the
  main window. A row can also be clicked.
- **Typing in the address box** suggests up to six pages from the bookmarks and this
  session's history, those whose site starts with the typed text first. Nothing is
  marked, so `Enter` opens what was typed; `Down` marks a suggestion (`Up` from the
  first goes back to the typed text), and `Enter` or a click opens it in the tab.
  `Escape` closes the suggestions. Nothing is sent anywhere.
- **`Ctrl+F`** turns the address box into a find field for the active page: matches
  are highlighted, and the box ends with where the current one is ("3/12"). Pressed
  in the picture-in-picture page, it finds in that page. Clicking the page keeps the
  highlights and the count; clicking the count goes to the next match (`Shift`+click,
  the previous one) and scrolling over it steps through them. `Escape` in the box,
  emptying it or switching tabs ends it.
- **`Ctrl+H`** turns the address box into a search through the pages visited since
  Fermata started, newest first, listed under it. Typing filters by title or address;
  picking one switches to the tab showing it, or opens it in the active tab if that
  is a new, empty one, else in a new tab. The list is
  kept only in memory, at most 200 pages, and closing Fermata forgets it.
- **`Ctrl+B`** does the same with the bookmarks, and **`Ctrl+J`** with this
  session's downloads (`Enter` or a click opens the file; `Shift+Enter` or a
  right-click shows it in its folder). A download still saving shows how far it got
  ("45% of 120.3 MB"); `Enter` or a click on it offers to cancel it. A failed one
  says why ("Failed: connection lost"). While saving, the file is named
  `name.part`, and gets its name once complete, so an unfinished file is never taken
  for the real one. While any download saves, a ring around the address box fills
  from the left as far as they have got together (all round, fainter, while a size is
  not known). Closing the tab that started a download does not stop it. In any of these lists, `Shift+Delete` removes
  the marked entry: a bookmark is deleted, a download's file stays where it is.
- Closing Fermata while downloads are saving asks first, since closing cancels them.
- **After a crash** (or Windows restarting with Fermata open), the next start says how
  many tabs were open; `Ctrl+Shift+T` or **Reopen N tabs from last time** at the top
  of the settings menu brings them back. They wait asleep, so only the one that was
  active loads. Isolated tabs are not brought back.
- **`Ctrl+D`** bookmarks the page, or removes its bookmark. Bookmarks are kept in
  `bookmarks.txt` next to `preferences.json`, one address and title per line.
  **Import bookmarks…** in the menu adds those of a bookmarks file exported from any
  other browser (HTML).
- **`Ctrl+Enter`** in the address box opens what was typed in picture-in-picture,
  leaving the current page as it is.

## Notes

`Ctrl+Alt+N` opens a small text panel over the top-right of the page for jotting
things down. `Escape` or `Ctrl+Alt+N` hides it and the text stays; pressing it while
the page has focus brings the notes back to the front. The wheel scrolls them under
the pointer, even while the page has focus; `Ctrl+Backspace` / `Ctrl+Delete` delete a
word, `Ctrl+A` selects everything. The text is kept only in
memory: it is never written to disk and is gone when Fermata closes.

## Sound

A tab playing sound shows two small bars after its dot (they stay through quiet
moments, and go after three seconds of silence), and they are its controls,
on the tab and in the picture-in-picture strip alike:

- **Click the dot** to pause what it plays; the dot shrinks to half its size and the
  bars fade. Click it again to play.
- **Click the small bar** to turn the tab's sound down by 10% (not below 10%; mute
  for silence), **the big bar** to turn it up by 10%. The new level shows briefly, in
  the toolbar, or in the picture-in-picture strip for its tab.
- **Right-click** the dot or bars, or press `Ctrl+Alt+M` for the active tab, to mute
  or unmute it (the bars are struck through). A tab playing sound keeps playing in the background and does not
sleep while it plays (nor in the minute after it stops, so a pause between songs does
not end the music). Other background tabs are paused, and a muted tab is too.

## Isolated tabs

`Ctrl+Shift+N` opens a tab with its own cookie jar, like a private window: it starts
logged out everywhere, sees none of the other tabs' cookies or storage, and they see
none of its. Its dot has a ring around it. Links and popups it opens share its jar.
The jar is kept only in memory and is thrown away when its last tab closes; its pages
stay out of this session's history and the reopen list. Isolated tabs do not sleep,
since sleeping would empty the jar.

## Picture-in-picture

One tab can sit in a small window that stays above other windows, Fermata's included,
while the main window shows other tabs: a chat, music or a stream you keep in view.
It goes back over a window that comes to the front, such as a full-screen game that
puts itself on top. Only a game in exclusive full screen covers it, as it covers every
window; its borderless or windowed full screen does not.

- `Ctrl+Alt+P` moves the active tab there: it leaves the tab strip, and the main
  window shows the tab beside it (a new, empty one if it was the only tab). While a
  page is in picture-in-picture, it brings that page back and shows it, pressed in
  either window (as double-clicking the strip); in a link preview, the previewed page
  moves there, sending the first one back as a background tab.
- `Ctrl+Alt+Shift+P` puts the picture-in-picture page back on the tab strip without
  showing it (as middle-clicking the strip), from either window. Followed by
  `Ctrl+Alt+P`, it swaps the active tab in. Dragging a tab out of the window swaps in
  one move.
- **Shortcuts inside the page** work on it: bookmark, copy its address, fill a login,
  developer tools, mute, close, and find (typed in the main window's address box,
  matches in the page). Those that open something in the main window (new tab, the
  lists, the address box, notes, the menu) bring the main window forward.
- **Dragging a tab out of the window** does the same as `Ctrl+Alt+P`: the window
  appears as soon as the pointer leaves the main window and follows it until the
  button is let go. Bringing it back over the main window before letting go hides
  the window again: over the tab strip it is a tab again at once, in the background,
  and drags like any other, so its place shows as it moves (out of the window again,
  it goes back to picture-in-picture); on the pages, it splits as any dropped tab (the
  preview shows where). Let go anywhere else and it stays in picture-in-picture.
- The window has no buttons. Its top strip shows the tab like the active tab in the
  toolbar (dot, hollow while loading, and title), with the toolbar's loading line
  along its bottom while the page loads, and moves the window; its edges resize it.
  It opens at the bottom-right of the screen and keeps its place and size until
  Fermata closes.
- **Double-click the strip** to bring the page back into the tab strip and show it;
  **middle-click the strip** to put it back without showing it. `Alt+F4` on the
  window, or `Ctrl+W` inside the page, closes the tab (`Ctrl+Shift+T` reopens it).
- **Overlay mode** (`Ctrl+Alt+O` in the page, or **Picture-in-picture overlay** in
  the Shortcuts menu): the window turns see-through and clicks pass through it to
  whatever is below, while it stays on top. `Ctrl+Alt+O` ends it from anywhere in
  Windows, as do switching to the window (`Alt+Tab`, the taskbar) and bringing back or
  closing the page. While on, Fermata holds that key combo for itself; if another app
  already holds it, overlay mode does not start, so the window is never left out of
  reach.
- **Reaching it from the keyboard:** `Ctrl+Tab` (it is the last row of the list), or
  Windows' `Alt+Tab`, which lists the window under its page's title (as does Fermata's
  taskbar button, which it shares). Either puts the keyboard in the page; `Ctrl+Tab`
  inside it returns to the main window.
- The page stays live and is never put to sleep, and it does not count towards
  **Tabs kept in RAM**.
- With **Hide from screenshots and screen sharing** on, the window is hidden from
  captures too.


### Player

Made shorter than about 180 px while its page has sound, the window shows a player
instead of the page:

- in the strip, the title the page gives the system's media controls (the tab's title
  when it gives none); below it, the artist and the site;
- a progress bar with the time played and the length: click or drag it to seek
  ("Live" for a stream);
- previous, play/pause and next. Previous and next are dimmed when the page does not
  offer them (as on YouTube for the first video of a mix);
- the volume as a slider (click or drag; 10% to 100% in steps of 5%) and the level,
  which mutes when clicked (as does a right-click anywhere on the player).

The page stays loaded and keeps playing; making the window taller shows it again.
With sound, the window can be made as short as the player. While the player shows, it
reads the page's state once a second; it reads nothing otherwise.

## Mouse

- **Click** a tab to switch to it; **middle-click** it to close it; **Alt+click** it
  to put it beside the active page, **Alt+right-click** to put it below, with `Ctrl`
  for left and above (see Split view).
- **Double-click empty top-bar space** to open a new tab. At least 48 px after the
  last tab, before the settings icon, always stays empty for this, however many tabs
  are open.
- **Middle-click or Ctrl+click a link** (or follow one that opens a new window) to
  open it in a tab at the end of the strip. It loads at once in the background and
  stays awake, outside **Tabs kept in RAM**, until you have looked at it.
- **Shift+click a link** to preview it in a panel over the page, which dims behind
  it; no tab is added. `Escape`, a click on the dimmed page or a middle-click on the
  panel's strip closes it; **double-click the strip** to keep the page as a tab next
  to the one it came from. Switching tabs closes it too. One preview at a time.
  A video in it going full screen fills the panel, as one in picture-in-picture fills
  its window; `Escape` leaves full screen (a second `Escape` closes the preview), and
  keeping the page as a tab leaves it too.
- **Back and forward** also work with the mouse's side buttons. A tab that slept
  remembers the pages it went through (up to 50), so going back still works after
  it wakes.
- **Sign-in and payment popups** (a window a site opens with a set size after you
  click) open as an active tab next to the page that opened it, still connected to
  it, and close themselves when done. Both stay awake while the popup is open.
- **Fullscreen** (a video's fullscreen button) hides the top bar and fills the screen;
  `Escape` or the page's own button leaves it, as does switching tabs. In a link
  preview or picture-in-picture, the video fills just that panel or window, and
  leaves full screen when the page comes back as a tab.
- **Ctrl+scroll** over a page zooms it. Any zoom other than 100% shows at the end of
  the address box. Each tab keeps its own zoom, even after it sleeps, until Fermata closes.
- **Drag a tab onto a page** to split: a see-through preview shows the half it will
  take, towards the nearest edge. In the middle of a page of a split, the preview
  covers the whole page and the drop swaps the two. On the line between two pages,
  the tab goes there and that row is shared equally. On the outer edge of the page
  area, the tab goes along that edge, beside every page, at an equal share. Drop a
  split tab back on the strip, outside its group, to take it out; double-click it to pop it out and show
  it alone. **Drag the line** between split pages to resize
  them; dragging it close to an edge ends the split.
- **Drag a tab along the strip** to reorder it; it takes the place of the tab under
  the pointer. Over a split's group it goes past the whole group, on the side of the
  group's middle the pointer is on: tabs of a split stay together.
- Tabs shrink as more open, down to their dot and the first few letters of the
  title (a shrunk tab drops its sound bars); past that the strip scrolls.
- **Scroll wheel** over the tab strip slides it sideways, only when there are more
  tabs than fit.
- **Drag** the top bar to move the window.
- **Settings icon** opens the menu. At the top, **Shortcuts** lists every action with
  its key, for when the key is not known: new tab, new isolated tab, reopen closed
  tab, duplicate tab; bookmark this page, the bookmarks, history and downloads lists; find in page,
  copy page address, picture-in-picture, mute, notes, fill a login from KeePassXC and
  developer tools. Then **Keep this site signed in**, **Turn off blocking on this
  site** (while uBlock Origin Lite runs) and, after strict HTTPS refused the page,
  **Allow this site without HTTPS** (see [PRIVACY.md](PRIVACY.md)).
  Then the settings, in groups: the **Search engine** (DuckDuckGo, Brave Search,
  Startpage, Mullvad Leta, Mojeek, and a self-hosted engine first); the **Theme**
  (following Windows, light or dark); **Privacy**
  (blocking ads with uBlock Origin Lite, blocking trackers and third-party cookies,
  refusing and hiding cookie banners, resisting fingerprinting, forgetting sites that
  are not open in a tab, no referrer to other sites, hiding from screenshots and
  screen sharing, clearing copies after 10 seconds, permissions refused without asking, and the site exceptions: sites
  kept signed in, allowed without HTTPS or with blocking off, and remembered
  permission answers;
  choosing one undoes it); **Connection** (encrypted DNS, strict HTTPS, falling back
  when a service is down, letting the network pick a proxy); **Pages** (JavaScript, the right-click menu on pages, playing
  DRM-protected media, and **Extensions**: see below);
  **Performance** (tabs kept in RAM, software rendering). Then **Import bookmarks…** and **Set as
  default browser…**. At the bottom: **Check for updates (Fermata *version*)**: if
  GitHub has a newer release, Fermata asks, then downloads it, checks it, puts it in
  place of the running exe and restarts into it with the tabs (Fermata never checks
  by itself; see [PRIVACY.md](PRIVACY.md)). A choice applies and saves at once. A setting changed from its
  default shows a `•` after its name (submenus too, when anything inside differs).
  Menus follow Fermata's dark look.
- **Extensions** (Pages > Extensions): Chromium extensions put in
  `%APPDATA%\Fermata\extensions` (**Open the extensions folder** opens it), each an
  unpacked folder holding its `manifest.json` (unzip a downloaded one there first,
  with right-click > Extract All). Each is listed and on until unticked there. Turning one on or off restarts the engine, which reloads the pages. The
  engine has no toolbar buttons for extensions, so **Open *name*'s page** opens an
  extension's options page (or its popup, if it has none) as a tab. Their settings
  start fresh every run (the session profile is deleted on close), and isolated tabs
  run none.

## Keyboard and mouse parity

| Action | Keyboard | Mouse |
|---|---|---|
| Focus / leave the address bar | `Ctrl+L` / `Escape`, `Enter` | Click it / click the page |
| New tab | `Ctrl+T` | Double-click empty top-bar space |
| Close tab | `Ctrl+W` | Middle-click the tab |
| Switch tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` | Click the tab, or a row of the `Ctrl+Tab` list |
| Reorder tabs | — | Drag a tab along the strip |
| Preview a link / close / keep | — / `Escape` / — | Shift+click it / click the dimmed page / double-click the strip |
| Back / forward | `Alt+←` / `Alt+→` | Mouse side buttons |
| Mute / unmute | `Ctrl+Alt+M` | Right-click a tab's sound bars |
| Pause / play a tab's sound | — | Click the dot of a tab with sound |
| Tab volume down / up 10% | — | Click its small / big sound bar |
| Zoom the page | `Ctrl+plus` / `Ctrl+minus`, `Ctrl+0` | `Ctrl+scroll` |
| Split the page | — | Alt+click / Alt+right-click a tab, or drag it onto the page |
| Pop a page out and show it | — | Double-click its tab |
| Span a whole edge | — | Drop a tab on the outer edge of the page area |
| Picture-in-picture / back | `Ctrl+Alt+P` | Drag a tab out of the window / double-click the strip |
| Picture-in-picture back, not shown | `Ctrl+Alt+Shift+P` | Middle-click the strip |
| Picture-in-picture overlay / back | `Ctrl+Alt+O` (from anywhere while on) | — |
| Swap / turn / leave a split | `Ctrl+Alt+Enter` / `Ctrl+Alt+Shift+Enter` / `Ctrl+Alt+Backspace` | Drop a tab in the middle of a page / onto another page's edge / back on the strip |
| Resize / close a side | — | Drag the line / to an edge |
| Reach overflowing tabs | Active tab scrolls into view | Scroll wheel |
| Open / close the settings menu | `Ctrl+,` / `Escape` | Settings icon / click elsewhere |
| Change a setting | Arrow keys, `Enter` | Click |
| Window controls | `Win+arrows`, `Alt+F4` | Window buttons, drag the top bar |

## Tab indicators

- **Accent dot with halo:** the active tab.
- **Outlined group:** the tabs of a split; filled while the split is on screen, where
  the other pages show a gray dot.
- **Gray dot:** a live background tab (only with `maxLiveTabs` above 1).
- **Faded dot:** a sleeping tab. Its page is closed and uses no memory; clicking it
  reloads the page from its last address.
- **Hollow dot:** the tab is loading. The dot itself does not animate.
- **Loading line:** while the active page loads, a thin white line along the bottom
  of the top bar moves towards about 80% (pages do not say how far along they are),
  fills when the page is ready and goes. It redraws 20 times a second, only while
  loading.

Titles hide once tabs get narrow; this is intentional.

## Changing shortcuts

Shortcuts have no Settings control. Edit the `shortcuts` section of
`%APPDATA%\Fermata\preferences.json` while Fermata is closed:

```json
"shortcuts": {
  "focusAddress": "Ctrl+L",
  "newTab": "Ctrl+T",
  "isolatedTab": "Ctrl+Shift+N",
  "closeTab": "Ctrl+W",
  "nextTab": "Ctrl+Tab",
  "previousTab": "Ctrl+Shift+Tab",
  "reopenTab": "Ctrl+Shift+T",
  "duplicateTab": "Ctrl+Shift+K",
  "customize": "Ctrl+,",
  "fillLogin": "Ctrl+Shift+L",
  "devTools": "F12",
  "leaveSplit": "Ctrl+Alt+Backspace",
  "pictureInPicture": "Ctrl+Alt+P",
  "pipBack": "Ctrl+Alt+Shift+P",
  "pipOverlay": "Ctrl+Alt+O",
  "find": "Ctrl+F",
  "history": "Ctrl+H",
  "toggleMute": "Ctrl+Alt+M",
  "notes": "Ctrl+Alt+N",
  "swapSplit": "Ctrl+Alt+Enter",
  "turnSplit": "Ctrl+Alt+Shift+Enter",
  "bookmark": "Ctrl+D",
  "bookmarks": "Ctrl+B",
  "downloads": "Ctrl+J",
  "copyLink": "Ctrl+Shift+C"
}
```

A combo is any of `Ctrl`, `Shift`, `Alt`, `Meta` joined with `+`, followed by one
key. Keys that also work inside web pages: `A`–`Z`, `0`–`9`, `F1`–`F12`, `Tab`,
`Enter`, `Backspace`, `Escape`, `,`, `.`, `/` and `\` (written `\\` in the file). Keys are matched by
position on a US layout. A `Ctrl+Alt` combo is ignored while AltGr is held, so
layouts that type characters with AltGr keep them.
Use at least `Ctrl` or `Alt` so the combo does not interfere with typing.

If a shortcut stops working, delete
`preferences.json`. Fermata recreates it with the defaults on the next launch.

## How it works

Each web page runs in its own WebView2 instance, which receives key presses before
Fermata does. Every page view registers a WebView2 accelerator-key hook, and the
address box checks its own key presses the same way (`forwarded_shortcut` in
`app/src/privacy.rs`). When a combo matches a configured shortcut, the key
press is kept from the page and Fermata runs the action. All other keys reach the page
unchanged.
