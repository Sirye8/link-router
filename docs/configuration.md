# Configuration

Link Router reads `%APPDATA%\LinkRouter\config.toml`. Set the `LINKROUTER_CONFIG`
environment variable to use a different file. `linkrouter init` creates the file
with the browsers found on your PC.

After each edit, run `linkrouter check`. The engine reloads the file whenever it
changes. If a change has a mistake, the engine keeps the last working version and
writes the reason to `%LOCALAPPDATA%\LinkRouter\logs\engine.log`. Every save made
through Link Router first copies the old file to `backups\`, which keeps the ten
newest copies.

## Top level

```toml
version = 1                  # required
fallback_browser = "brave"   # a browser id from [browsers]
app_order = ["spotify"]      # optional: the order of edited app rules
```

## Browsers

```toml
[browsers.brave]
name = "Brave"
path = 'C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe'
kind = "chromium"            # chromium, firefox or other
# args = ["--new-window", "{url}"]   # for kind = "other" only
```

Single quotes keep backslashes in Windows paths as they are.

## Apps from the catalog

Run `linkrouter catalog` to see each app's link categories and whether they are on.

```toml
[apps.spotify]
enabled = true

[apps.spotify.categories.artist]
enabled = false                      # turn one category off

[apps.spotify.categories.track]
open = { uri = "spotify:album:{id}" }  # changing a category makes it an edited app rule
```

Steam and Discord were off by default before 1.3. If your config.toml still has
`enabled = false` under `[apps.steam]` or `[apps.discord]`, turn them on in
**Apps** or change it to `true`.

## Your own rules

Rules are checked in this order, and the first one that matches wins:

1. Your rules, from top to bottom of the file.
2. App rules you edited, in `app_order`.
3. Built-in app rules, with the more specific rule first.

Holding the bypass key (Alt) or pausing Link Router skips all of them and
opens the browser.

```toml
[[rule]]
name = "GitHub repositories in GitHub Desktop"
match = { hosts = ["github.com"], path_regex = '^/(?<owner>[\w.-]+)/(?<repo>[\w.-]+)/?$' }
open = { uri = "x-github-client://openRepo/https://github.com/{owner}/{repo}" }
fallback = { browser = "firefox" }   # optional, replaces fallback_browser for this rule
```

### Conditions (`match`)

All the conditions you write must match. An empty `match = {}` matches every web
link, and `linkrouter check` warns about it.

| Key | Matches |
|---|---|
| `hosts` | Exact host names: `["github.com"]` does not match `gist.github.com` |
| `domains` | A domain and all of its subdomains: `["github.com"]` |
| `schemes` | Defaults to `["http", "https"]` |
| `url`, `url_prefix` | The whole link, or its beginning |
| `url_regex`, `path_regex` | Regular expressions. Named groups such as `(?<id>…)` become variables |
| `path` | Path patterns with `*` and `?`, for example `["/watch", "*.pdf"]` |
| `query` | Query values by name, for example `{ v = "*" }` |
| `fragment` | The part after `#` |
| `any` | A list of conditions where at least one must match |
| `exclude` | A list of conditions where none may match |

Regular expressions run in linear time, so a pattern cannot slow Link Router down.

### Destinations (`open` and `fallback`)

Use exactly one of these:

| Key | Does |
|---|---|
| `uri = "app:…"` | Opens an application address. Web, `file:` and script schemes are refused |
| `program = 'C:\…\app.exe'`, `args = [...]`, `cwd` | Starts a program. Only full paths to `.exe` files are allowed |
| `browser = "id"`, `profile`, `container`, `url` | Opens a browser. `container` needs Brave 1.95 or newer. `url = "https://…{path}"` sends a rewritten http or https link instead of the original |
| `ask = true` | Asks where to open it (settings app; falls back until then) |
| `ignore = true` | Does nothing |

`only_if_running = "Spotify.exe"` uses the fallback when that program is not running.

### Variables

`{url}`, `{encoded_url}`, `{scheme}`, `{host}`, `{domain}` (the host without
`www.`), `{path}`, `{query}`, `{fragment}`, `{seg1}`, `{seg2}`, and so on for path
segments, plus every named regex group. Write `{{` and `}}` for literal braces.

Each value fills one argument and never splits into two. A value that would make
an argument start with `-` or `/` is refused, so a link cannot turn into an
option for the program.

## Links clicked in a browser

Links from other programs always follow the rules. For a link clicked inside
Brave, Chrome or Edge, the extension first looks at what you chose for it:

| Value | What a click does |
|---|---|
| `ask` | Opens the page as usual and offers the app in a small popup. This is the default |
| `app` | Opens the app. The page you clicked on stays as it is |
| `app-from-other-sites` | The same, but links clicked on the site itself open there, so you can still use its web version |
| `browser` | Opens the page and never asks |

`browser_clicks` in `[settings]` sets this for everything. These two sections
change it for one site or one kind of link:

```toml
[browser_sites]
"store.steampowered.com" = "app"       # the site and its subdomains
"open.spotify.com" = "ask"

[browser_links]
"spotify.album" = "browser"            # app.category, as listed by `linkrouter catalog`
"Work mail" = "app"                    # or the id of your own rule; its name if it has no id
```

A kind of link goes before its site, a longer site name goes before a shorter
one, and `browser_clicks` comes last. Choices with a time limit, such as "for 1
hour", go before lasting ones with the same name. They are kept in `state.toml`
and end on their own.

The popup stays on top of the page until you answer it, close it, or go to a page
no app can open. Once it has shown three times on a site within ten minutes, it
leaves that site alone for `ask_again_minutes`. The extension's toolbar button
shows the count or the time left and can reset it, for one site or all of them.
Invitations are counted separately, so one is still offered while the rest of the
site is on cooldown. Holding Alt on a link starts the cooldown at once. Closing
the browser clears it.

A choice only decides between the page and the app. Which app opens still comes
from your rules and the apps you turned on.

## Settings

Everything in `[settings]` can also be changed in the Settings window. A missing
key keeps its default, shown here.

```toml
[settings]
show_tray_icon = true                  # routing works the same without the icon
notices = "first-three"                # "always", "first-three" (per link type) or "never"
bypass_key = "alt"                     # hold while clicking to open in the browser; "off" to turn off
browser_clicks = "ask"                 # links clicked in a browser: "ask", "app", "app-from-other-sites" or "browser"
ask_again_minutes = 30                 # cooldown after three popups on a site in ten minutes; 0 for none
open_copied_link_shortcut = "Ctrl+Alt+L"   # routes the link on the clipboard; "" to turn off
game_mode = "hold"                     # "hold" keeps links until a full-screen game ends; "open" opens them at once
game_programs = []                     # extra games by file name, such as ["eldenring.exe"]
tracking_cleanup = false               # remove utm_source and similar from routed links
never_clean = []                       # hosts never cleaned, on top of the built-in list
brave_private_windows = false          # let the extension route links in private windows (Brave, Chrome or Edge)
history = "full"                       # "full", "sites" (site names only) or "off"
history_days = 30                      # 1 to 3650
resolve_short_links = true             # look up spotify.link and similar to see where they go
check_catalog_updates = true           # daily, signed updates to the app catalog
check_app_updates = true               # daily check for a new release; nothing installs on its own
```

The last three are the only things that use the internet. Each can be turned off
on its own. Catalog updates are accepted only when they carry the project's
signature.

The Settings window's theme, accent colour, background, density and animations
only change that window, so they are kept in `%APPDATA%\LinkRouter\appearance.json`
instead.

## Private links

Jam invitations and short links are marked private. Logs, `linkrouter test` and
history show only the site, never the invitation code. Links from private browser
windows are never stored.
