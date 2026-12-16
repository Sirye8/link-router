//! `linkrouter`: the command line for setting up, checking and trying rules.

use std::path::Path;
use std::process::ExitCode;

use linkrouter_core::ipc::{Request, Response, Source};
use linkrouter_core::model::Verification;
use linkrouter_core::router::first_link;
use linkrouter_core::state::{PauseChoice, describe_remaining, unix_now};
use linkrouter_core::{Context, Decision, Outcome, Plan, Step, Tier, catalog, config};
use linkrouter_windows::signals::{ENGINE_MUTEX, ENGINE_QUIT, Event, SingleInstance};
use linkrouter_windows::{browsers, discovery, dispatch, input, paths, register, registry, setup};

mod native;
mod system;
mod update;

pub use native::{native_host_doctor, native_host_install, native_host_uninstall};

const HELP: &str = "\
Link Router: open web links in the right application.

Usage: linkrouter <command>

Setting up
  install [--no-startup] [--quiet]
                           Copy Link Router to %LOCALAPPDATA%\\Programs\\LinkRouter, register it
                           and start it. Then choose it as the default browser in Windows Settings.
                           --quiet opens no Windows page (the setup window uses it)
  uninstall [--remove-settings] [--quiet]
                           Remove everything install added; settings stay unless asked.
                           --quiet opens no Windows page and leaves the program folder
  register | unregister    Register the programs in this folder as a web link handler (for development)
  default                  Open the Windows page where Link Router becomes the default
  init [--force]           Create the configuration file with the browsers found on this PC
  doctor                   Check the configuration, engine, registration and apps
  update [--check]         Install the newest release after checking its signature

Using
  test <link> [--bypass] [--private]
                           Show what would happen to a link, without opening it
  open <link> [--bypass]   Route a link and open it
  open --clipboard         Route the first link on the clipboard
  last                     Open the last routed link in the browser
  history [text] [--clear] Show routed links, newest first, or clear the history
  pause [15m|1h|tomorrow|on]
                           Open links in the browser for a while (default 1h)
  resume                   End a pause

Rules
  check                    Check the configuration file and the built-in catalog
  rules [--enable <id>]    List the active rules, or turn one back on after a loop
  catalog                  List the built-in integrations and their link categories
  apps [--all]             Show which integrations are installed, and other apps that open links

Engine
  status                   Show the engine's state and where files are
  engine start|stop|restart
                           Start the engine, or stop it (links then open in the browser
                           until it is started again)

The configuration file is %APPDATA%\\LinkRouter\\config.toml.
Set LINKROUTER_CONFIG to use another file.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        [] | ["help" | "-h" | "--help"] => {
            println!("{HELP}");
            Ok(())
        }
        ["install", flags @ ..] if flags.iter().all(|f| matches!(*f, "--no-startup" | "--quiet")) => {
            system::install(!flags.contains(&"--no-startup"), flags.contains(&"--quiet"))
        }
        ["uninstall", flags @ ..] if flags.iter().all(|f| matches!(*f, "--remove-settings" | "--quiet")) => {
            system::uninstall(flags.contains(&"--remove-settings"), flags.contains(&"--quiet"))
        }
        ["register"] => system::register_here(),
        ["unregister"] => system::unregister(),
        ["default"] => system::open_default_page(),
        ["doctor"] => system::doctor(),
        ["update"] => update::update(false),
        ["update", "--check"] => update::update(true),
        ["init"] => init(false),
        ["init", "--force"] => init(true),
        ["check"] => check(),
        ["test", rest @ ..] => link_command(rest, false),
        ["open", "--clipboard"] => open_clipboard(),
        ["open", rest @ ..] => link_command(rest, true),
        ["history"] => history(""),
        ["history", "--clear"] => engine_request(Request::ClearHistory),
        ["history", search] => history(search),
        ["last"] => print_result(dispatch::ask_and_launch(Request::LastLink)),
        ["pause"] => pause("1h"),
        ["pause", choice] => pause(choice),
        ["resume"] => engine_request(Request::Pause { until: None }),
        ["rules"] => rules(),
        ["rules", "--enable", id] => engine_request(Request::EnableRule { id: (*id).to_owned() }),
        ["catalog"] => list_catalog(),
        ["apps"] => apps(false),
        ["apps", "--all"] => apps(true),
        ["status"] => status(),
        ["engine", "start"] => engine_start(),
        ["engine", "stop"] => engine_stop(),
        ["engine", "restart"] => engine_stop().and_then(|()| engine_start()),
        _ => Err("Unknown command. Run `linkrouter help` for the list.\n".to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", e.trim_end());
            ExitCode::FAILURE
        }
    }
}

fn apps(all: bool) -> Result<(), String> {
    let found = discovery::discover(&setup::catalog());
    let _ = discovery::save_cache(&found);
    let cfg = setup::load(&paths::config_file()).ok().map(|(c, _)| c);
    println!("Integrations");
    for d in &found.integrations {
        let on = cfg.as_ref().and_then(|c| c.apps.get(&d.id)).is_some_and(|a| a.enabled);
        let state = match (d.installed, on) {
            (true, true) => "on",
            (true, false) => "installed, off",
            (false, true) => "on, but not installed",
            (false, false) => "not installed",
        };
        println!("  {:<16} {:<22} {}", d.name, state, d.app.as_deref().unwrap_or(""));
    }
    let others: Vec<_> = found.schemes.iter().filter(|s| s.integration.is_none() && (all || !s.system)).collect();
    println!("\nOther apps that open links ({}){}", others.len(), if all { "" } else { ", without Windows' own; --all shows them" });
    for s in others {
        println!("  {:<24} {}", format!("{}:", s.scheme), s.app);
    }
    println!("\nTo send a website to one of these apps, add a [[rule]] whose open uses its scheme. See docs/configuration.md.");
    Ok(())
}

fn history(search: &str) -> Result<(), String> {
    match dispatch::ask(Request::History { search: search.to_owned(), limit: 50 }).map_err(|e| e.describe())? {
        Response::History { entries } if entries.is_empty() => println!("No history yet."),
        Response::History { entries } => {
            let offset = input::local_offset_secs();
            for e in entries {
                let t = (e.at as i64 + offset).rem_euclid(86_400);
                let mark = if e.ok { " " } else { "!" };
                println!("{mark} {:02}:{:02}  {:<10} {} \u{2192} {}", t / 3600, t / 60 % 60, e.source, e.link, e.detail);
            }
        }
        Response::Error { message } => return Err(message),
        other => return Err(format!("Unexpected answer from the engine: {other:?}")),
    }
    Ok(())
}

fn print_result(r: Result<String, String>) -> Result<(), String> {
    r.map(|text| println!("{text}"))
}

fn engine_request(request: Request) -> Result<(), String> {
    match dispatch::ask(request).map_err(|e| e.describe())? {
        Response::Done { message } => {
            println!("{message}");
            Ok(())
        }
        Response::Error { message } => Err(message),
        other => Err(format!("Unexpected answer from the engine: {other:?}")),
    }
}

fn pause(choice: &str) -> Result<(), String> {
    let choice = PauseChoice::parse(choice).ok_or("Choose 15m, 1h, tomorrow, on (until resumed), or a time such as 30m or 2h.")?;
    let until = choice.until(unix_now(), input::local_offset_secs());
    engine_request(Request::Pause { until: Some(until) })?;
    println!("Links open in the browser for {}. Run `linkrouter resume` to end it.", describe_remaining(until, unix_now()));
    Ok(())
}

fn open_clipboard() -> Result<(), String> {
    let text = input::clipboard_text().map_err(|e| format!("The {e}."))?;
    let link = first_link(&text).ok_or("The clipboard has no web link.")?;
    let outcome = dispatch::open_link(&link, Context::default(), Source::Clipboard)?;
    println!("{}", outcome.text);
    Ok(())
}

pub fn init(force: bool) -> Result<(), String> {
    let path = paths::config_file();
    if path.exists() && !force {
        return Err(format!("{} already exists. Use `linkrouter init --force` to replace it; the old file is kept in backups.", path.display()));
    }
    let found = browsers::installed();
    let fallback = browsers::preferred(&found).ok_or("No browser was found in the registry, so there is nothing to fall back to.")?;
    let text = config::default_config_text(&found, &fallback.id);
    config::save_config_text(&path, &text)?;
    println!("Created {}", path.display());
    for b in &found {
        println!("  {:<10} {}{}", b.id, b.name, if b.id == fallback.id { "  (fallback)" } else { "" });
    }
    println!("\nNext: `linkrouter check`, then `linkrouter test <link>`.");
    Ok(())
}

fn check() -> Result<(), String> {
    let p = catalog::check(&setup::catalog());
    if !p.errors.is_empty() {
        return Err(format!("The built-in catalog has problems:\n{p}"));
    }
    let path = paths::config_file();
    let router = setup::load_router(&path).map_err(|e| format!("{}:\n{e}", path.display()))?;
    println!("{} is valid: {} active rule(s).", path.display(), router.rules().len());
    for w in router.warnings() {
        println!("Warning: {w}");
    }
    Ok(())
}

fn link_command(rest: &[&str], open: bool) -> Result<(), String> {
    let mut ctx = Context::default();
    let mut link = None;
    for &word in rest {
        match word {
            "--bypass" => ctx.bypass = true,
            "--private" if !open => ctx.private = true,
            w if w.starts_with("--") => return Err(format!("Unknown option {w}.")),
            w if link.is_none() => link = Some(w),
            _ => return Err("Give one link.".into()),
        }
    }
    let link = link.ok_or("Give a link, for example: linkrouter test https://open.spotify.com/track/...")?;
    if open {
        let outcome = dispatch::open_link(link, ctx, Source::CommandLine)?;
        println!("{}", outcome.text);
    } else {
        let router = setup::load_router(&paths::config_file())?;
        let decision = router.route(link, ctx).map_err(|e| format!("This link cannot be routed: {e}"))?;
        describe(&decision);
    }
    Ok(())
}

fn describe(d: &Decision) {
    println!("Link:     {}", d.display);
    match &d.outcome {
        Outcome::Open(step) => println!("Opens:    {} in {}", plan_text(step, d.sensitive), step.label),
        Outcome::Resolve { resolver } => println!("Opens:    resolved first by the {resolver} resolver (arrives in phase 2; for now it falls back)"),
        Outcome::Fallback { .. } => println!("Opens:    {} in {}", plan_text(&d.fallback, d.sensitive), d.fallback.label),
        Outcome::Ask => println!("Opens:    asks you where to open it (for now it falls back)"),
        Outcome::Ignore => println!("Opens:    nothing; the rule ignores it"),
    }
    println!("Why:      {}", d.reason());
    if let Outcome::Open(step) = &d.outcome {
        if let Some(name) = &step.only_if_running {
            println!("Only if:  {name} is running");
        }
        if let Plan::OpenUri { scheme, .. } = &step.plan
            && !registry::scheme_registered(scheme)
        {
            println!("Note:     nothing is registered for {scheme}: links on this PC, so it will fall back");
        }
        println!("Fallback: {}", d.fallback.label);
    }
    if !d.matches.is_empty() {
        println!("Matching rules, in order:");
        for (i, m) in d.matches.iter().enumerate() {
            let decided = !matches!(d.outcome, Outcome::Fallback { .. });
            let mark = if decided && Some(i) == d.winner { "*" } else { " " };
            println!("  {mark} {} {:>2}  {}", m.tier, m.position, m.name);
        }
    }
    if d.private {
        println!("Private window: this link would not be kept in history.");
    }
}

fn plan_text(step: &Step, sensitive: bool) -> String {
    match &step.plan {
        Plan::OpenUri { uri, scheme } if sensitive => format!("{scheme}:… (private address hidden)"),
        Plan::OpenUri { uri, .. } => uri.clone(),
        Plan::Run { program, args, .. } => {
            let name = Path::new(program).file_name().map_or_else(|| program.display().to_string(), |n| n.to_string_lossy().into_owned());
            if sensitive { format!("{name} (arguments hidden)") } else { format!("{name} {}", args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")) }
        }
    }
}

fn quote(a: &str) -> String {
    if a.is_empty() || a.contains([' ', '"']) { format!("\"{}\"", a.replace('"', "\\\"")) } else { a.to_owned() }
}

fn rules() -> Result<(), String> {
    let router = setup::load_router(&paths::config_file())?;
    let rules = router.rules();
    if rules.is_empty() {
        println!("No active rules. Every link opens in the fallback browser.");
    }
    let mut last = None;
    for r in &rules {
        if last != Some(r.tier) {
            println!(
                "{}",
                match r.tier {
                    Tier::Custom => "Your rules (in your order):",
                    Tier::App => "App rules you edited (in app order):",
                    Tier::Catalog => "Built-in app rules (most specific first):",
                }
            );
            last = Some(r.tier);
        }
        println!("  {:>2}. {}", r.position, r.name);
    }
    match router.candidate_sites() {
        Some(sites) => println!("\nSites the browser extension will watch: {}", sites.join(", ")),
        None => println!("\nA rule matches links on any site, so the browser extension will check every link."),
    }
    Ok(())
}

fn list_catalog() -> Result<(), String> {
    let cat = setup::catalog();
    let config = config::load_config(&paths::config_file()).ok();
    println!("Built-in catalog {}", cat.version);
    for i in &cat.integrations {
        let app = config.as_ref().and_then(|c| c.apps.get(&i.id));
        let app_on = app.is_some_and(|a| a.enabled);
        let installed = i.schemes.iter().all(|s| registry::scheme_registered(s));
        println!("\n{} [{}]  {}{}", i.name, i.id, if app_on { "on" } else { "off" }, if installed { "" } else { "  (not installed on this PC)" });
        for c in &i.categories {
            let set = app.and_then(|a| a.categories.get(&c.id));
            let on = app_on && set.and_then(|s| s.enabled).unwrap_or(c.default_enabled);
            let how = match c.verification {
                Verification::Documented => "documented",
                Verification::Verified => "tested",
                Verification::Community => "community",
                Verification::Unverified => "untested",
            };
            let edited = if set.is_some_and(|s| s.matcher.is_some() || s.open.is_some() || s.fallback.is_some()) { ", edited" } else { "" };
            println!("  {} {:<12} {} ({how}{edited})", if on { "+" } else { "-" }, c.id, c.name);
        }
    }
    println!("\nTurn an app on in config.toml with [apps.<id>] enabled = true.");
    Ok(())
}

fn status() -> Result<(), String> {
    let path = paths::config_file();
    match dispatch::ask(Request::Status) {
        Ok(Response::Status(st)) => {
            println!("Engine:        running (version {}, process {})", st.version, st.pid);
            let now = unix_now();
            match st.paused_until {
                Some(t) if t > now => println!("Routing:       paused, {} left", describe_remaining(t, now)),
                _ => println!("Routing:       on, {} active rule(s)", st.active_rules),
            }
            if st.links_waiting > 0 {
                println!("Game mode:     {} link(s) waiting for the game or presentation to end", st.links_waiting);
            }
            if let Some(p) = &st.config_problem {
                println!("Configuration: the last change has a problem; the previous version is in use\n{p}");
            }
            for id in &st.rules_off_after_loop {
                println!("Turned off:    rule {id} after its links came straight back (linkrouter rules --enable {id})");
            }
        }
        Ok(_) => {}
        Err(e) => println!("Engine:        {}", e.describe()),
    }
    println!("Configuration: {}{}", path.display(), if path.exists() { "" } else { " (missing; run `linkrouter init`)" });
    println!("Backups:       {}", config::backup_dir(&path).display());
    println!("Logs:          {}", paths::log_dir().display());
    let default = register::current_default();
    println!(
        "Web links:     {}",
        if register::is_default() {
            "Link Router is the default".to_owned()
        } else {
            format!("open with {} (run `linkrouter default` to change)", default.as_deref().unwrap_or("unknown"))
        }
    );
    Ok(())
}

fn engine_start() -> Result<(), String> {
    if SingleInstance::is_held(ENGINE_MUTEX) {
        println!("The engine is already running.");
        return Ok(());
    }
    linkrouter_windows::client::spawn_engine(&[])?;
    for _ in 0..60 {
        if dispatch::ask(Request::Status).is_ok() {
            println!("The engine is running. Its log is in {}", paths::log_dir().display());
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("The engine did not start. See {}", paths::log_dir().join("engine.log").display()))
}

fn engine_stop() -> Result<(), String> {
    if !SingleInstance::is_held(ENGINE_MUTEX) {
        println!("The engine is not running.");
        return Ok(());
    }
    // Like Exit in the tray: links open in the browser until it is started again.
    let _ = dispatch::ask(Request::SetRouting { enabled: false });
    Event::signal(ENGINE_QUIT);
    for _ in 0..60 {
        if !SingleInstance::is_held(ENGINE_MUTEX) {
            println!("The engine has stopped. Links open in the browser until it is started again.");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("The engine was asked to stop but is still running.".into())
}
