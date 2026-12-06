# Still 1.0.0 Beta 4

Beta 4 adds KeePassXC logins and handles more of the prompts sites put in front of
their pages.

## What changed

- **Logins from KeePassXC:** press `Ctrl+Shift+L` on a sign-in page to fill a login
  saved in a running KeePassXC; press again for the site's next login. Turn on
  **Browser Integration** in KeePassXC's settings and approve Still once. The
  address KeePassXC sees is the page's real one, so lookalike sites get nothing, and
  Still stores no passwords. A locked database brings up KeePassXC's unlock window
  and the login is filled once it is open. Details in `docs/PRIVACY.md`.
- **Age gates** that only ask you to declare your age are answered by themselves, and
  the page shows as soon as the gate is gone. Mature-content notices such as Twitch's
  are accepted too, also when switching channels. Sign-ups and ID checks are left
  alone.
- **Cookie banners** are refused before they are drawn: the page is watched for its
  first ten seconds, then left alone.
- **YouTube opens dark** from the first page of a session when Windows is in dark
  mode, instead of flashing white.
- **Closing the last tab closes Still**, as in Firefox. A page closing itself still
  cannot.
- **Toolbar:** the empty spot for double-clicking a new tab is now after the last tab
  instead of between the address bar and the tabs.
- Sites are asked for US English whatever language Windows uses.

`Still.exe` is 0.67 MB (was 0.54 MB); the KeePassXC code does nothing until the
shortcut is pressed.

## Windows notice

Still is not digitally signed yet, so Windows SmartScreen may show **Unknown
publisher**. Download only from the official GitHub release and compare the SHA-256
checksums before running it. A warning naming a specific detected threat is
different; do not bypass it, and report the detection through GitHub Issues.

## Send bugs

Found a bug? Open a GitHub Issue or send me a friend request on Discord at **srt_alban**.

## Checksums

- `Still-1.0.0-beta.4-Windows-x64-portable.zip` — SHA-256: `797FE27EF02B9106CC3FC6CA7A034E8E44CEB1DB531E0A76B5E83CFC012DC1D9`
- `Still.exe` — SHA-256: `CB936A972AE003DD18FB083ECE6C20CB7984BC9349A7F965949372779CC80F71`
