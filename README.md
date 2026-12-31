<h1 align="center">Link Router</h1>

<p align="center">Open web links in the app they belong to, on Windows.</p>

<p align="center">
  <a href="https://github.com/Sirye8/link-router/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Sirye8/link-router?label=release"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue"></a>
  <a href="https://github.com/Sirye8/link-router/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/Sirye8/link-router/total"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-lightgrey">
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#usage">Usage</a> ·
  <a href="docs/configuration.md">Configuration</a> ·
  <a href="https://github.com/Sirye8/link-router/releases">Releases</a> ·
  <a href="https://github.com/Sirye8/link-router/issues">Issues</a>
</p>

<p align="center">
  <img src="docs/images/home.png" alt="The Link Router Settings window, Home page" width="820">
</p>

## Why

Someone sends you a Spotify Jam invite on Discord. You click it, and it opens a
browser tab that asks you to open Spotify, which then may or may not join the Jam.
The same happens with Steam store pages, Discord invites and many other links:
the desktop app is installed, but every click goes through the browser first.

Link Router sits where your default browser would. When you click a link, it
checks your rules and sends the link straight to the right app: Spotify, Steam,
Discord, or any program you name. Everything else opens in your browser as
before. In Brave, Chrome and Edge, a small extension covers links clicked inside
web pages: the page opens as usual and a small popup offers the app.

## Highlights

- **Spotify Jam invites open in Spotify.** `open.spotify.com/socialsession/…` links and
  `spotify.link` short links open in the Spotify app. Short links are looked up
  first, so you land in the right place.
- **Apps found for you.** Spotify, Steam and Discord come built in, with each
  kind of link (tracks, playlists, store pages, invites) on its own switch. Link
  Router also lists every other installed app that can open links.
- **Your own rules.** Send a site to an app, a program, another browser, a Brave
  profile or a Brave container. Rules are checked from the top; drag to reorder,
  and try any link in the simulator before you rely on it.
- **Web versions still work.** A link clicked in Brave, Chrome or Edge opens
  there, and a small popup asks if you want the app. It stays until you answer or
  close it. After three popups in ten minutes it leaves that site alone for
  30 minutes, or as long as you set.
- **A choice for each site.** Send every link on a site to the app, or only the
  albums, for an hour, until tomorrow or always. You can also keep a site in the
  browser for good. Set it in the popup, the extension's button or Settings.
- **The browser is the safety net.** If an app is missing, closed or fails to start, the
  link opens in your fallback browser. Full-screen games hold links and open them
  when you are done.
- **Private by default.** Jam codes, tokens and query values are never written
  to logs or history. Only three things use the internet, each with its own
  switch, and catalog updates are accepted only when signed.
- **Light.** The background engine uses about 3 MB of memory, does nothing
  between links and routes one in about 20 ms. The Settings window draws itself
  with Direct2D, like [Hookshot](https://github.com/Sirye8/hookshot) does, and uses no CPU while it sits open.
  Pause routing for 15 minutes, an hour or until tomorrow from the tray.
- **Looks like Windows.** Mica or Acrylic behind the window, nine themes, your
  Windows accent colour or your own, and a compact layout if you want more on
  screen. A search box finds any setting.

<p align="center">
  <img src="docs/images/popup.png" alt="The popup that offers to open an album page in Spotify" width="560">
  <img src="docs/images/toolbar.png" alt="The extension's toolbar popup with its controls" width="190">
</p>

<table>
  <tr>
    <td><img src="docs/images/apps.png" alt="Apps page with Spotify's link types" width="400"></td>
    <td><img src="docs/images/rules.png" alt="Rules page with custom rules" width="400"></td>
  </tr>
  <tr>
    <td><img src="docs/images/rule-editor.png" alt="Rule editor" width="400"></td>
    <td><img src="docs/images/simulator.png" alt="Rule simulator in the dark theme" width="400"></td>
  </tr>
  <tr>
    <td><img src="docs/images/activity.png" alt="Activity history" width="400"></td>
    <td><img src="docs/images/browser.png" alt="Browser extension settings in the Catppuccin theme" width="400"></td>
  </tr>
</table>

## Install

Link Router runs on Windows 10 and 11 and needs no administrator rights.

1. Download `LinkRouter-<version>-setup.exe` from the
   [latest release](https://github.com/Sirye8/link-router/releases/latest) and
   run it. Windows may warn that it doesn't know the program, because it isn't
   code-signed: choose **More info**, then **Run anyway**.
2. Setup shows each step as it goes. It puts Link Router in
   `%LOCALAPPDATA%\Programs\LinkRouter`, adds it to the Start menu, starts it
   with Windows and starts it now. When it's done you can open Link Router, or
   open **Default apps** in Windows Settings.
3. Windows only lets you pick the default browser yourself. On that page, set
   Link Router for HTTP and HTTPS. `linkrouter default` opens it again later.
4. Using Brave, Chrome or Edge? Open **Settings › Browser** in Link Router and
   follow the three steps to load the extension. Setup already put it in the program folder.

**Release files**

| File | What it's for |
| --- | --- |
| `LinkRouter-<version>-setup.exe` | Installs everything, the browser extension included |
| `LinkRouter-<version>-windows-x64.zip` | The same programs to unzip yourself; run `.\linkrouter.exe install` in that folder (`--no-startup` to skip starting with Windows) |
| `LinkRouter-<version>-browser-extension.zip` | Only the extension for Brave, Chrome and Edge, for loading it with **Load unpacked** |

Each file has a `.sha256` checksum and a `.sig` signature next to it.

**Updating:** run `linkrouter update`, or run the new setup file, which tells
you which version it replaces. Your rules and settings stay. `update` installs a
release only if its signature matches. Both also update the extension, which
reloads itself if you loaded it from the program folder. Coming from 1.3 or
older, press **Reload** on the browser's extensions page once. Pages that were
open during an update need a refresh before the popup works on them.

**Removing it:** find Link Router in Windows' list of installed apps, or press
**Remove** in **Settings › Advanced**. A small window removes it and asks whether
to delete your settings too. From a terminal, `linkrouter uninstall` does the
same and keeps your settings unless you add `--remove-settings`.

## Usage

Once it is the default for web links, there is nothing to do: click links as
usual. Open **Link Router** from the Start menu or the tray icon to turn apps
on or off, write rules, see recent links or pause routing.

The extension's button opens the page you are on in its app. The choices for that
site, the ones for every other site, pausing and routing are in there too.

Hold **Alt** while clicking to open one link in the browser without being asked.
To send one straight to the app, right-click it and choose **Open in desktop
application**. Press **Ctrl+Alt+L** to route the link you just copied.

The same things work from a terminal:

```powershell
linkrouter test https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC   # what would happen, without opening it
linkrouter open https://store.steampowered.com/app/1145360           # route and open a link
linkrouter pause 1h                                                  # browser only for an hour
linkrouter history spotify                                           # recent links that mention Spotify
linkrouter doctor                                                    # check that everything is set up
```

A rule in `%APPDATA%\LinkRouter\config.toml` looks like this:

```toml
[[rule]]
name = "Work mail in its container"
match = { hosts = ["mail.example.com"] }
open = { browser = "brave", container = "Work" }
```

The Settings window writes the same file and keeps your comments.
`linkrouter help` lists every command.

## Documentation

| Topic | Where |
|---|---|
| Rules, apps, browsers and every setting | [docs/configuration.md](docs/configuration.md) |
| Building, layout and releases | [DEVELOPMENT.md](DEVELOPMENT.md) |
| Built-in apps and their links | [catalog/builtin.toml](catalog/builtin.toml), or `linkrouter catalog` |
| Problems and requests | [Issues](https://github.com/Sirye8/link-router/issues) |

## License

Link Router is free software under the [GNU General Public License v3.0 or later](LICENSE).
You can use, share and change it; if you share a changed version, it stays under
the same license.

<details>
<summary>Third-party notices</summary>

The Settings and setup windows draw themselves with code from
[Hookshot](https://github.com/Sirye8/hookshot), by the same author and under the
same license. The programs also include open source Rust crates under MIT,
Apache-2.0, BSD, ISC, Zlib, Boost, Unicode and CDLA licenses. [NOTICE](NOTICE) lists
every crate and version, and [licenses/](licenses) holds each one's license text.

</details>
