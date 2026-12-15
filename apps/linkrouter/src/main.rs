//! `linkrouter`: the command line for setting up, checking and trying rules.

use std::path::Path;
use std::process::ExitCode;

use linkrouter_core::model::Verification;
use linkrouter_core::{Context, Decision, Outcome, Plan, Step, Tier, catalog, config};
use linkrouter_windows::signals::{ENGINE_MUTEX, ENGINE_QUIT, Event, SingleInstance};
use linkrouter_windows::{browsers, launch, paths, registry, setup};

const HELP: &str = "\
Link Router: open web links in the right application.

Usage: linkrouter <command>

  init [--force]           Create the configuration file with the browsers found on this PC
  check                    Check the configuration file and the built-in catalog
  test <link> [--bypass] [--private]
                           Show what would happen to a link, without opening it
  open <link> [--bypass]   Route a link and open it
  rules                    List the active rules in the order they are checked
  catalog                  List the built-in integrations and their link categories
  status                   Show where files are and whether the engine is running
  engine start|stop        Start or stop the background engine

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
        ["init"] => init(false),
        ["init", "--force"] => init(true),
        ["check"] => check(),
        ["test", rest @ ..] => link_command(rest, false),
        ["open", rest @ ..] => link_command(rest, true),
        ["rules"] => rules(),
        ["catalog"] => list_catalog(),
        ["status"] => status(),
        ["engine", "start"] => engine_start(),
        ["engine", "stop"] => engine_stop(),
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

fn init(force: bool) -> Result<(), String> {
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
    let p = catalog::check(&catalog::builtin());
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
    let router = setup::load_router(&paths::config_file())?;
    let decision = router.route(link, ctx).map_err(|e| format!("This link cannot be routed: {e}"))?;
    if open {
        let report = launch::execute(&decision)?;
        println!("{}", report.text);
    } else {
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
            && !registry::scheme_registered(scheme) {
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
            println!("{}", match r.tier {
                Tier::Custom => "Your rules (in your order):",
                Tier::App => "App rules you edited (in app order):",
                Tier::Catalog => "Built-in app rules (most specific first):",
            });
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
    let cat = catalog::builtin();
    let config = config::load_config(&paths::config_file()).ok();
    println!("Built-in catalog {}", cat.version);
    for i in &cat.integrations {
        let app = config.as_ref().and_then(|c| c.apps.get(&i.id));
        let app_on = app.is_some_and(|a| a.enabled);
        let installed = i.schemes.iter().all(|s| registry::scheme_registered(s));
        println!(
            "\n{} [{}]  {}{}",
            i.name,
            i.id,
            if app_on { "on" } else { "off" },
            if installed { "" } else { "  (not installed on this PC)" }
        );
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
    println!("Configuration: {}{}", path.display(), if path.exists() { "" } else { " (missing; run `linkrouter init`)" });
    println!("Backups:       {}", config::backup_dir(&path).display());
    println!("Logs:          {}", paths::log_dir().display());
    println!("Engine:        {}", if SingleInstance::is_held(ENGINE_MUTEX) { "running" } else { "not running" });
    if path.exists() {
        match setup::load_router(&path) {
            Ok(r) => println!("Rules:         {} active", r.rules().len()),
            Err(e) => println!("Rules:         the file has problems, run `linkrouter check`\n{e}"),
        }
    }
    let default = registry::Key::open(registry::Root::CurrentUser, r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice")
        .and_then(|k| k.string(None, Some("ProgId")));
    println!("Web links now open with: {} (Link Router takes over in phase 2)", default.as_deref().unwrap_or("unknown"));
    Ok(())
}

fn engine_start() -> Result<(), String> {
    if SingleInstance::is_held(ENGINE_MUTEX) {
        println!("The engine is already running.");
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("linkrouter-engine.exe");
    if !exe.is_file() {
        return Err(format!("{} is missing. Build it with `cargo build`.", exe.display()));
    }
    std::process::Command::new(&exe).spawn().map_err(|e| format!("Could not start the engine: {e}"))?;
    for _ in 0..40 {
        if SingleInstance::is_held(ENGINE_MUTEX) {
            println!("The engine is running. Its log is in {}", paths::log_dir().display());
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(format!("The engine did not start. See {}", paths::log_dir().join("engine.log").display()))
}

fn engine_stop() -> Result<(), String> {
    if !Event::signal(ENGINE_QUIT) {
        println!("The engine is not running.");
        return Ok(());
    }
    for _ in 0..40 {
        if !SingleInstance::is_held(ENGINE_MUTEX) {
            println!("The engine has stopped.");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("The engine was asked to stop but is still running.".into())
}
