//! Changes to the configuration file made by the Settings app. Each one keeps
//! the user's comments and layout, and returns the new text only if the
//! result is still a valid configuration.

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::choices::{Clicks, Scope};
use crate::config::parse_config;

fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse().map_err(|e| format!("The file is not valid TOML: {e}"))
}

fn finish(doc: DocumentMut) -> Result<String, String> {
    let out = doc.to_string();
    parse_config(&out)?;
    Ok(out)
}

fn rules(doc: &mut DocumentMut) -> Result<&mut ArrayOfTables, String> {
    doc.get_mut("rule").and_then(Item::as_array_of_tables_mut).ok_or_else(|| "There are no custom rules.".to_string())
}

fn rule(doc: &mut DocumentMut, index: usize) -> Result<&mut Table, String> {
    rules(doc)?.get_mut(index).ok_or_else(|| format!("There is no rule {}.", index + 1))
}

/// Puts the tables back in `order`, keeping the places in the file they used.
fn reorder(aot: &mut ArrayOfTables, order: Vec<Table>) {
    let mut positions: Vec<Option<isize>> = aot.iter().map(Table::position).collect();
    positions.sort();
    aot.clear();
    for (mut table, pos) in order.into_iter().zip(positions) {
        table.set_position(pos);
        aot.push(table);
    }
}

pub fn set_rule_enabled(text: &str, index: usize, enabled: bool) -> Result<String, String> {
    let mut doc = parse(text)?;
    let r = rule(&mut doc, index)?;
    if enabled {
        r.remove("enabled");
    } else {
        r["enabled"] = value(false);
    }
    finish(doc)
}

/// Moves the rule at `from` so it ends up at `to` (both counted from 0).
pub fn move_rule(text: &str, from: usize, to: usize) -> Result<String, String> {
    let mut doc = parse(text)?;
    let aot = rules(&mut doc)?;
    if from >= aot.len() || to >= aot.len() {
        return Err("There is no such rule.".into());
    }
    let mut tables: Vec<Table> = aot.iter().cloned().collect();
    let moved = tables.remove(from);
    tables.insert(to, moved);
    reorder(aot, tables);
    finish(doc)
}

pub fn delete_rule(text: &str, index: usize) -> Result<String, String> {
    let mut doc = parse(text)?;
    let aot = rules(&mut doc)?;
    if index >= aot.len() {
        return Err("There is no such rule.".into());
    }
    aot.remove(index);
    if aot.is_empty() {
        doc.remove("rule");
    }
    finish(doc)
}

/// Copies a rule just below itself, with " (copy)" after its name and no id.
pub fn duplicate_rule(text: &str, index: usize) -> Result<String, String> {
    let mut doc = parse(text)?;
    let aot = rules(&mut doc)?;
    let mut tables: Vec<Table> = aot.iter().cloned().collect();
    let mut copy = tables.get(index).cloned().ok_or("There is no such rule.")?;
    copy.remove("id");
    let name = copy.get("name").and_then(Item::as_str).unwrap_or("Rule").to_owned();
    copy["name"] = value(format!("{name} (copy)"));
    copy.decor_mut().clear();
    tables.insert(index + 1, copy);
    // One more table than before: give it the place after the last one.
    let last = aot.iter().filter_map(Table::position).max().unwrap_or(0);
    aot.push(Table::new());
    if let Some(t) = aot.get_mut(aot.len() - 1) {
        t.set_position(Some(last + 1));
    }
    reorder(aot, tables);
    finish(doc)
}

/// Replaces the rule at `index`, or adds it at the top when `index` is `None`.
/// `rule_toml` is the body of one `[[rule]]`, such as `name = "x"\nmatch = {...}`.
pub fn put_rule(text: &str, index: Option<usize>, rule_toml: &str) -> Result<String, String> {
    let parsed: DocumentMut = rule_toml.parse().map_err(|e| format!("The rule is not valid: {e}"))?;
    let new = parsed.as_table().clone();
    let mut doc = parse(text)?;
    if doc.get("rule").is_none() {
        doc["rule"] = Item::ArrayOfTables(ArrayOfTables::new());
    }
    let aot = rules(&mut doc)?;
    let mut tables: Vec<Table> = aot.iter().cloned().collect();
    match index {
        Some(i) => {
            let old = tables.get_mut(i).ok_or("There is no such rule.")?;
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            tables.insert(0, new);
            let last = aot.iter().filter_map(Table::position).max().unwrap_or(isize::MAX / 2);
            aot.push(Table::new());
            if let Some(t) = aot.get_mut(aot.len() - 1) {
                t.set_position(Some(last + 1));
            }
        }
    }
    reorder(aot, tables);
    finish(doc)
}

/// The body of one rule as it is written in the file, for editing as text.
pub fn rule_text(text: &str, index: usize) -> Result<String, String> {
    let mut doc = parse(text)?;
    let table = rule(&mut doc, index)?.clone();
    let mut out = DocumentMut::new();
    for (key, item) in table.iter() {
        out[key] = item.clone();
    }
    Ok(out.to_string().trim().to_owned() + "\n")
}

/// Turns an integration, or one of its link categories, on or off.
pub fn set_app_enabled(text: &str, app: &str, category: Option<&str>, enabled: bool) -> Result<String, String> {
    let mut doc = parse(text)?;
    if doc.get("apps").is_none() {
        let mut t = Table::new();
        t.set_implicit(true);
        doc["apps"] = Item::Table(t);
    }
    let apps = doc["apps"].as_table_mut().ok_or("`apps` must be a table")?;
    if apps.get(app).is_none() {
        apps[app] = Item::Table(Table::new());
    }
    let entry = apps[app].as_table_like_mut().ok_or("the app entry must be a table")?;
    match category {
        None => entry.insert("enabled", value(enabled)),
        Some(cat) => {
            if entry.get("categories").is_none() {
                let mut t = Table::new();
                t.set_implicit(true);
                entry.insert("categories", Item::Table(t));
            }
            let cats = entry.get_mut("categories").and_then(Item::as_table_like_mut).ok_or("categories must be a table")?;
            if cats.get(cat).is_none() {
                cats.insert(cat, Item::Table(Table::new()));
            }
            let c = cats.get_mut(cat).and_then(Item::as_table_like_mut).ok_or("the category must be a table")?;
            c.insert("enabled", value(enabled))
        }
    };
    finish(doc)
}

/// Changes the general settings for clicks in a browser. `None` leaves one as it is.
pub fn set_browser_clicks(text: &str, clicks: Option<Clicks>, ask_again_minutes: Option<u32>) -> Result<String, String> {
    let clicks = clicks.map(|c| ("browser_clicks", c.id().into()));
    let again = ask_again_minutes.map(|m| ("ask_again_minutes", i64::from(m).into()));
    crate::config::edit_settings(text, &clicks.into_iter().chain(again).collect::<Vec<_>>())
}

/// Sets or, with `None`, removes a choice for links clicked in a browser.
pub fn set_browser_choice(text: &str, scope: &Scope, clicks: Option<Clicks>) -> Result<String, String> {
    let (table, key) = match scope {
        Scope::Site(s) => ("browser_sites", s),
        Scope::Links(k) => ("browser_links", k),
    };
    let mut doc = parse(text)?;
    if doc.get(table).is_none() {
        if clicks.is_none() {
            return Ok(text.to_owned());
        }
        doc[table] = Item::Table(Table::new());
    }
    let t = doc[table].as_table_like_mut().ok_or_else(|| format!("`{table}` must be a table"))?;
    match clicks {
        Some(c) => drop(t.insert(key, value(c.id()))),
        None => drop(t.remove(key)),
    }
    if t.is_empty() {
        doc.remove(table);
    }
    finish(doc)
}

/// Sets a top-level key such as `fallback_browser`.
pub fn set_top(text: &str, key: &str, v: toml_edit::Value) -> Result<String, String> {
    let mut doc = parse(text)?;
    doc[key] = value(v);
    finish(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = r#"version = 1
fallback_browser = "edge"

[browsers.edge]
name = "Edge"
path = 'C:\Edge\msedge.exe'
kind = "chromium"

# First, with a comment that must stay.
[[rule]]
name = "One"
match = { hosts = ["one.example"] }
open = { browser = "edge" }

[[rule]]
name = "Two"
match = { hosts = ["two.example"] }
open = { browser = "edge" }

[[rule]]
name = "Three"
match = { hosts = ["three.example"] }
open = { browser = "edge" }

[settings]
notices = "never"
"#;

    fn names(text: &str) -> Vec<String> {
        parse_config(text).unwrap().rules.iter().map(|r| r.name.clone()).collect()
    }

    #[test]
    fn moves_rules_and_keeps_comments_and_other_tables() {
        let out = move_rule(BASE, 2, 0).unwrap();
        assert_eq!(names(&out), ["Three", "One", "Two"]);
        assert!(out.contains("# First, with a comment that must stay."));
        assert!(out.find("[settings]").unwrap() > out.rfind("[[rule]]").unwrap(), "{out}");
        assert_eq!(names(&move_rule(&out, 0, 2).unwrap()), ["One", "Two", "Three"]);
        assert!(move_rule(BASE, 5, 0).is_err());
    }

    #[test]
    fn turns_rules_off_and_on() {
        let off = set_rule_enabled(BASE, 1, false).unwrap();
        assert!(!parse_config(&off).unwrap().rules[1].enabled);
        let on = set_rule_enabled(&off, 1, true).unwrap();
        assert_eq!(on, BASE);
    }

    #[test]
    fn deletes_duplicates_and_adds_rules() {
        assert_eq!(names(&delete_rule(BASE, 0).unwrap()), ["Two", "Three"]);
        let dup = duplicate_rule(BASE, 1).unwrap();
        assert_eq!(names(&dup), ["One", "Two", "Two (copy)", "Three"]);
        assert!(dup.find("[settings]").unwrap() > dup.rfind("[[rule]]").unwrap(), "{dup}");
        let added = put_rule(BASE, None, "name = \"New\"\nmatch = { hosts = [\"new.example\"] }\nopen = { browser = \"edge\" }").unwrap();
        assert_eq!(names(&added), ["New", "One", "Two", "Three"]);
        let replaced = put_rule(BASE, Some(1), "name = \"Second\"\nmatch = { hosts = [\"2.example\"] }\nopen = { browser = \"edge\" }").unwrap();
        assert_eq!(names(&replaced), ["One", "Second", "Three"]);
        assert!(put_rule(BASE, None, "name = \"Bad\"").is_err(), "a rule without match must be refused");
    }

    #[test]
    fn rule_text_round_trips() {
        let body = rule_text(BASE, 1).unwrap();
        assert!(body.starts_with("name = \"Two\""), "{body}");
        assert_eq!(put_rule(BASE, Some(1), &body).unwrap(), BASE);
    }

    #[test]
    fn changes_only_the_general_setting_it_is_given() {
        let one = set_browser_clicks(BASE, Some(Clicks::Browser), None).unwrap();
        let two = parse_config(&set_browser_clicks(&one, None, Some(15)).unwrap()).unwrap().settings;
        assert_eq!((two.browser_clicks, two.ask_again_minutes), (Clicks::Browser, 15));
        assert_eq!(set_browser_clicks(BASE, None, None).unwrap(), BASE);
    }

    #[test]
    fn sets_and_removes_browser_choices() {
        let site = Scope::Site("open.spotify.com".into());
        let kind = Scope::Links("spotify.album".into());
        let one = set_browser_choice(BASE, &site, Some(Clicks::App)).unwrap();
        let two = set_browser_choice(&one, &kind, Some(Clicks::Browser)).unwrap();
        let c = parse_config(&two).unwrap();
        assert_eq!((c.browser_sites["open.spotify.com"], c.browser_links["spotify.album"]), (Clicks::App, Clicks::Browser));
        assert_eq!(set_browser_choice(&two, &kind, None).unwrap(), one);
        assert_eq!(set_browser_choice(&one, &site, None).unwrap().trim(), BASE.trim());
        assert_eq!(set_browser_choice(BASE, &site, None).unwrap(), BASE);
    }

    #[test]
    fn turns_apps_and_categories_on_and_off() {
        let out = set_app_enabled(BASE, "spotify", None, true).unwrap();
        assert!(parse_config(&out).unwrap().apps["spotify"].enabled);
        let out = set_app_enabled(&out, "spotify", Some("podcast"), false).unwrap();
        assert_eq!(parse_config(&out).unwrap().apps["spotify"].categories["podcast"].enabled, Some(false));
    }
}
