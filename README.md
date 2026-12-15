<h1 align="center">Link Router</h1>

<p align="center">Open web links in the app they belong to, on Windows.</p>

<p align="center">
  <a href="https://github.com/Sirye8/link-router/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Sirye8/link-router?label=release"></a>
  <a href="#license"><img alt="License" src="https://img.shields.io/github/license/Sirye8/link-router"></a>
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
before. In Brave, a small extension does the same for links clicked inside web
pages.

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
- **Brave extension.** Catches clicks inside Brave too, with Alt-click or the
  right-click menu to skip the rules once.
- **The browser is the safety net.** If an app is missing, closed or fails to start, the
  link opens in your fallback browser. Full-screen games hold links and open them
  when you are done.
- **Private by default.** Jam codes, tokens and query values are never written
  to logs or history. Only three things use the internet, each with its own
  switch, and catalog updates are accepted only when signed.
- **Light.** The background engine uses about 7 MB of memory and routes a link
  in about 20 ms. Pause it for 15 minutes, an hour or until tomorrow from the tray.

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
    <td><img src="docs/images/brave.png" alt="Brave settings in the black theme" width="400"></td>
  </tr>
</table>

## Install

Link Router runs on Windows 10 and 11.

1. Download `LinkRouter-<version>-windows-x64.zip` from the
   [latest release](https://github.com/Sirye8/link-router/releases/latest) and
   unzip it anywhere.
2. In that folder, run:

   ```powershell
   .\linkrouter.exe install
   ```

   This copies Link Router to `%LOCALAPPDATA%\Programs\LinkRouter`, adds it to
   the Start menu, starts it with Windows (leave that out with `--no-startup`)
   and starts it now. No administrator rights are needed.
3. Windows only lets you change the default browser yourself. Open
   **Settings › Apps › Default apps › Link Router** and set it for HTTP and
   HTTPS, or run `linkrouter default` to go straight there.
4. Using Brave? Open **Settings › Browser** in Link Router and follow the three
   steps to load the extension.

To update, run `linkrouter update`. It installs a new release only if its
signature matches. To remove everything, run `linkrouter uninstall`; your
settings stay unless you add `--remove-settings`.

## Usage

Once it is the default for web links, there is nothing to do: click links as
usual. Open **Link Router** from the Start menu or the tray icon to turn apps
on or off, write rules, see recent links or pause routing.

Hold **Alt** while clicking to open one link in the browser. Press
**Ctrl+Alt+L** to route the link you just copied.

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

The Settings window is built with [Slint](https://slint.dev), used under the
GNU GPL v3. The programs also include open source Rust crates under MIT,
Apache-2.0, BSD, ISC, Zlib, Boost, Unicode and CDLA licenses. [NOTICE](NOTICE) lists
every crate and version, and [licenses/](licenses) holds each one's license text.

</details>
