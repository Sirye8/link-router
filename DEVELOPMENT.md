# Development

Link Router is a Rust workspace for Windows 10 and 11. You need a recent stable
Rust (edition 2024) and, for the extension, Brave, Chrome or Edge.

```powershell
cargo build
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

`target\debug\linkrouter.exe help` lists the commands. To try the programs from
the build folder without installing, run `target\debug\linkrouter.exe register`
(and `unregister` when done). This registers the handler and the extension helper
for your user; it does not change your default browser.

## Layout

| Path | What it is |
|---|---|
| `crates/linkrouter-core` | Rule model, matching, rule order, templates, redaction, double-click and loop guard, configuration and comment-keeping edits, catalog, signatures, engine messages. No Windows calls, so it builds and tests anywhere. |
| `crates/linkrouter-windows` | Launching, registry, browser and app discovery, Brave containers and helper checks, notices, shortcuts, named mutexes and events, folder watching, logs |
| `apps/linkrouter` | The `linkrouter` command line, including install, doctor and update |
| `apps/linkrouter-engine` | The background engine: named pipe, tray icon, shortcut, notices, game mode, history, daily update checks |
| `apps/linkrouter-handler` | The small program Windows starts for each web link. It hands the link to the engine |
| `apps/linkrouter-native-host` | The extension helper. It passes messages between the extension and the engine |
| `apps/linkrouter-settings` | The Settings and remove windows |
| `extension/` | The browser extension for Brave, Chrome and Edge (Manifest V3) |
| `catalog/builtin.toml` | Built-in apps and their link types, with tests. Signed by `catalog/builtin.toml.sig` |
| `tools/sign` | Signs the catalog and releases |
| `tools/package.ps1` | Builds the setup file, the release zip and the extension zip, each with a SHA-256 file and a signature |
| `tools/notices.py` | Regenerates NOTICE and `licenses/` from the crates the programs use |
| `tools/make-icon.py` | Draws the app, tray and extension icons |
| `tools/make-social.py` | Draws the social preview picture for the GitHub page |

## How a link travels

1. Windows starts `linkrouter-handler.exe <link>` because Link Router is the
   default for HTTP and HTTPS. In Brave, Chrome or Edge, the page opens as usual
   and `offer.js` shows the popup. Where you chose the app, `content.js` holds
   the click and sends it through `linkrouter-native-host.exe` instead. The
   helper works out which browser started it: a link whose rule opens that same
   browser is handed back, and one for any other browser or app is opened there.
2. The handler or helper sends the link to the engine over the named pipe. If
   the engine is not running, the handler starts it, and opens the link in the
   fallback browser if it still cannot reach it.
3. The engine follows short links if needed, removes tracking if asked, picks
   the first matching rule (your rules, then edited apps, then the catalog) and
   opens the result. If the app is missing or the launch fails, the link opens
   in the fallback browser.

## The catalog

Edit `catalog/builtin.toml`, then sign it again:

```powershell
cargo build -p linkrouter-sign
target\debug\linkrouter-sign.exe sign catalog\builtin.toml
```

A test fails if the catalog and its signature do not match, so an unsigned
change cannot slip through. The signing key lives in
`%USERPROFILE%\.linkrouter\signing.key` and is never committed. Installed copies
download newer signed catalogs from `main` once a day.

## The extension

Load `extension/` unpacked on the extensions page of Brave, Chrome or Edge with
Developer mode on. The `key` in `manifest.json` keeps its ID at
`cldobngabhgdckkngbohlknaeihlblag` in every browser, which the helper's manifest
allows. The helper is registered under Chrome's key (Chrome and Brave read it)
and Edge's. `linkrouter doctor` lists the browsers and profiles that have it
loaded.

## Screenshots

```powershell
target\debug\linkrouter-settings.exe --screenshots docs\images
```

draws every Settings page with sample data, without a window and without reading
anything from your PC. Add `--live` to draw your own configuration instead;
don't commit those.

## Releases

1. Set the version in `Cargo.toml` (`MAJOR.MINOR.0`) and `extension/manifest.json`
   (`MAJOR.MINOR`), and commit it as `chore(release): set version to MAJOR.MINOR`.
   The extension reloads itself only when the version in its manifest changes.
2. If dependencies changed, run `python tools/notices.py` and commit NOTICE and
   `licenses/`.
3. Run `powershell -File tools\package.ps1`. It writes `LinkRouter-MAJOR.MINOR-setup.exe`,
   `-windows-x64.zip` and `-browser-extension.zip` to `dist\`, each with a `.sha256`
   and a `.sig` file.
4. Tag `vMAJOR.MINOR` and attach all nine files to the GitHub release.
   `linkrouter update` installs a release only when the `.sig` matches.

## Checked by hand

- Spotify tracks and an ended Jam open in Spotify from other apps and from the
  command line; `spotify.link` short links resolve first.
- Double clicks open once; pause sends links to the browser; the loop guard turns off a
  rule whose links come straight back.
- Game mode holds links while a full-screen program is in front and opens them
  afterwards.
- The extension helper refuses unknown messages and other extensions.
- In throwaway Brave, Chrome and Edge profiles driven over DevTools: the helper
  names the right browser, hands back links for that browser, opens links meant
  for another one, and leaves links without a rule alone.

Still to check by hand:

- [ ] Joining a live Jam, and a Jam link while Spotify is closed
- [ ] The extension in daily use across Brave profiles and containers
- [ ] Steam `steam://openurl/` and Discord invite addresses, before turning them on by default
