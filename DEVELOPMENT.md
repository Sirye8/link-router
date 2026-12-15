# Development

Build and test from the repository root:

```powershell
cargo build
cargo test
cargo clippy --all-targets
```

`target\debug\linkrouter.exe help` lists the commands.

## Layout

| Path | What it is |
|---|---|
| `crates/linkrouter-core` | The routing engine: rule model, matching, rule order, templates, redaction, double-click and loop guard, configuration, catalog. No Windows calls. |
| `crates/linkrouter-windows` | Launching, registry, browser discovery, process checks, named mutex and events, folder watching, log file |
| `apps/linkrouter` | The `linkrouter` command line |
| `apps/linkrouter-engine` | The background engine (no window) |
| `catalog/builtin.toml` | Built-in integrations. Its tests run with `cargo test` |
| `docs/configuration.md` | The configuration reference |

## Phase 1 status (15 December 2026)

Done:

- [x] Rule model, matching, the three-tier order, bypass and pause
- [x] Templates with per-argument safety checks, and the unsafe-scheme and `.exe`-only checks
- [x] Atomic configuration saves with 10 backups, a version check, and errors for unknown keys
- [x] Built-in catalog for Spotify (including Jam), Steam and Discord, with tests and safety checks
- [x] Windows launching with fallback when a scheme is missing, a program is missing, a required process is not running, a Brave version is too old for containers, or the launch fails
- [x] An engine that runs as a single instance, reloads the configuration, keeps the last working version, and stops on request
- [x] CLI: init, check, test, open, rules, catalog, status, engine start and stop
- [x] 51 tests. Measured with a release build: about 19 ms per routing decision including process start, engine idle at 6.8 MB, about 1.8 MB per executable

Checked by hand:

- [x] `linkrouter open` on a Spotify track sent it to Spotify
- [x] An unmatched link opened in Brave through the fallback
- [x] A broken configuration while the engine ran kept the last working one, then a fixed one reloaded

Still to check by hand:

- [ ] A live Jam joins through `linkrouter open` (only an ended Jam has been tested)
- [ ] A Jam link while Spotify is closed
- [ ] Steam `steam://openurl/` and Discord invite addresses, before turning them on by default

Moved to phase 2 or later:

- [ ] Named pipe between the engine and the link handler, with the handler registered as an HTTP/HTTPS app
- [ ] Spotify short-link resolver (`spotify.link`, `spotify.app.link`); these fall back for now
- [ ] `ask`, `open --clipboard`, `pause`, `doctor`
- [ ] Warning for rules that can never win, the sign-in page exclusion list, and a check that a Brave container exists
- [ ] Brave extension and native messaging host, then the Slint settings app
