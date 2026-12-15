# Fermata

[![Release](https://img.shields.io/github/v/release/nightmaredotdev/fermata-browser?include_prereleases&label=release)](https://github.com/nightmaredotdev/fermata-browser/releases)
[![Verify](https://github.com/nightmaredotdev/fermata-browser/actions/workflows/ci.yml/badge.svg)](https://github.com/nightmaredotdev/fermata-browser/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/github/license/nightmaredotdev/fermata-browser)](LICENSE)
![Windows 10 and 11, x64](https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4)

Fermata is a lightweight, private Windows browser built to use as little RAM as possible.

## Launch Fermata

1. Download `Fermata-1.0.0-beta.15-Windows-x64-portable.zip` from the official GitHub release.
2. Extract the ZIP file.
3. Double-click `Fermata.exe`.

Fermata supports Windows 10 and Windows 11. It is a single portable exe that installs nothing. Microsoft WebView2 is normally already installed with Windows; if it is missing, Fermata says so when you open a page.

Fermata is currently unsigned beta software. Windows may show **Unknown publisher**; this does not mean it detected malware. Only use downloads from this repository and compare their SHA-256 checksum with the one on the release page. A trusted signature is planned for a future release.

## Customize Fermata

Click the settings icon or press `Ctrl+,` to open the settings menu. No coding is required.

The theme follows Windows' light or dark setting by default, or stays light or dark (settings menu → Theme); Windows' high-contrast colours are always followed. The menu keeps only settings that can break a site or a feature.

Changes apply and save immediately. To restore the low-RAM defaults, close Fermata and delete `%APPDATA%\Fermata\preferences.json`.

Double-click empty top-bar space (or press `Ctrl+T`) for a new tab and middle-click a tab to close it. See [docs/SHORTCUTS.md](docs/SHORTCUTS.md) for every shortcut.

For the lowest memory use, keep one live tab. An empty tab runs no web engine at all, and sleep timing, background pausing, and no page preloading are already fixed. Software rendering in the settings menu trades CPU for less memory.

Found a bug? Open a GitHub Issue.

## Known limitations

- **No saved passwords.** Fermata never stores passwords or form data; it fills logins
  from [KeePassXC](https://keepassxc.org) (`Ctrl+Shift+L`), the only password manager it
  works with.
- **Extensions only from a folder.** uBlock Origin Lite is built in (the settings menu
  turns it on); other Chromium extensions can be put, unzipped, in a folder and
  turned on in the settings menu. There is no extension store
  and no toolbar button for them, their settings start fresh every run, and not every
  extension works in WebView2.
- **No sync, and no history across runs.** History lasts until Fermata closes; only
  bookmarks, settings and sites you choose to keep signed in are saved. After a crash,
  the open tabs can be reopened.
- **English only.** The interface is in English, and sites are asked for US English.
- **Windows 10 and 11, x64 only.**

## Formerly Still

Fermata was called Still until 1.0.0-beta.11. The first start of Fermata moves Still's
settings, bookmarks, kept sign-ins and KeePassXC pairing to `%APPDATA%\Fermata`, and if
Still was offered to Windows as a browser, offers Fermata in its place.

Fermata began as a fork of [Still](https://github.com/alban260112/still-browser) by its
original authors, released under the MIT license and credited in `LICENSE`. It has
since been rewritten and is developed separately; please report Fermata issues here.
