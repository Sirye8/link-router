//! State that every Link Router process must agree on and that must survive
//! a restart: a pause, routing turned off by "Exit", recent crashes, and rules
//! the loop guard turned off. Kept apart from the configuration because the
//! programs write it themselves.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::choices::Timed;

/// Crashes counted for "stop restarting".
pub const CRASH_LIMIT: usize = 3;
/// The window those crashes must fall in.
pub const CRASH_WINDOW_SECS: u64 = 5 * 60;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The user chose Exit. Links go straight to the fallback browser until
    /// Link Router is started again.
    pub routing_off: bool,
    /// Unix time a pause ends.
    pub pause_until: Option<u64>,
    /// Unix times the engine was restarted after it stopped unexpectedly.
    pub restarts: Vec<u64>,
    /// Set after too many restarts; cleared when the user starts Link Router.
    pub gave_up: bool,
    /// Rule ids the loop guard turned off.
    pub rules_off_after_loop: Vec<String>,
    /// The "how to reopen Settings" message was shown after hiding the tray icon.
    pub tray_hide_explained: bool,
    /// The current default browser when Link Router last checked, to notice once if another app takes over.
    pub last_seen_default: Option<String>,
    /// Unix time of the last check for catalog and app updates.
    pub last_update_check: u64,
    /// The newest app version already announced, so it is announced once.
    pub update_announced: Option<String>,
    /// Choices for links clicked in a browser that end by themselves.
    pub browser_choices: Vec<Timed>,
}

impl State {
    pub fn path(config_dir: &Path) -> PathBuf {
        config_dir.join("state.toml")
    }

    /// A missing or unreadable file is the default state: routing on.
    pub fn load(config_dir: &Path) -> Self {
        fs::read_to_string(Self::path(config_dir)).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(config_dir).map_err(|e| e.to_string())?;
        let path = Self::path(config_dir);
        let tmp = path.with_extension("toml.tmp");
        let text = toml::to_string(self).map_err(|e| e.to_string())?;
        let write = || -> std::io::Result<()> {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()
        };
        write().map_err(|e| e.to_string())?;
        fs::rename(&tmp, &path).map_err(|e| e.to_string())
    }

    /// The next moment a pause or a timed choice ends.
    pub fn next_end(&self, now: u64) -> Option<u64> {
        self.browser_choices.iter().map(|c| c.until).chain(self.pause_until).filter(|&t| t > now).min()
    }

    pub fn paused(&self, now: u64) -> bool {
        self.pause_until.is_some_and(|t| now < t)
    }

    /// Records a restart. `false` means too many: stop restarting.
    pub fn record_restart(&mut self, now: u64) -> bool {
        self.restarts.retain(|&t| now.saturating_sub(t) < CRASH_WINDOW_SECS);
        self.restarts.push(now);
        if self.restarts.len() >= CRASH_LIMIT {
            self.gave_up = true;
        }
        !self.gave_up
    }
}

/// The pause lengths offered everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseChoice {
    Minutes(u64),
    /// Until 4:00 tomorrow morning, local time.
    UntilTomorrow,
    /// Until resumed. Stored as a time far in the future.
    UntilResumed,
}

impl PauseChoice {
    pub fn parse(text: &str) -> Option<Self> {
        let t = text.trim().to_ascii_lowercase();
        match t.as_str() {
            "tomorrow" => return Some(Self::UntilTomorrow),
            "on" | "forever" | "until-resumed" => return Some(Self::UntilResumed),
            _ => {}
        }
        let (num, unit) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let n: u64 = num.parse().ok().filter(|&n| n > 0)?;
        match unit {
            "m" | "min" => Some(Self::Minutes(n)),
            "h" => Some(Self::Minutes(n.checked_mul(60)?)),
            _ => None,
        }
    }

    /// The Unix time the pause ends. `local_offset` is local time minus UTC, in seconds.
    pub fn until(self, now: u64, local_offset: i64) -> u64 {
        match self {
            Self::Minutes(m) => now + m * 60,
            Self::UntilResumed => now + 100 * 365 * 86_400,
            Self::UntilTomorrow => {
                let local = now as i64 + local_offset;
                let day_start = local - local.rem_euclid(86_400);
                let mut four = day_start + 4 * 3600;
                if four <= local {
                    four += 86_400;
                }
                (four - local_offset) as u64
            }
        }
    }
}

/// Seconds since 1970, now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// "12 min", "1 h 5 min", "until resumed".
pub fn describe_remaining(until: u64, now: u64) -> String {
    let left = until.saturating_sub(now);
    if left > 50 * 365 * 86_400 {
        return "until resumed".into();
    }
    let mins = left.div_ceil(60);
    if mins >= 60 { format!("{} h {} min", mins / 60, mins % 60) } else { format!("{mins} min") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_choices() {
        assert_eq!(PauseChoice::parse("15m"), Some(PauseChoice::Minutes(15)));
        assert_eq!(PauseChoice::parse("1h"), Some(PauseChoice::Minutes(60)));
        assert_eq!(PauseChoice::parse("tomorrow"), Some(PauseChoice::UntilTomorrow));
        assert_eq!(PauseChoice::parse("0m"), None);
        assert_eq!(PauseChoice::parse("x"), None);
    }

    #[test]
    fn until_tomorrow_is_the_next_four_am_local() {
        // 2026-12-15 22:00 UTC, in UTC+2 that is 00:00 on the 16th: next 4:00 is the same day.
        let now = 1_797_372_000;
        let until = PauseChoice::UntilTomorrow.until(now, 2 * 3600);
        assert_eq!(until - now, 4 * 3600);
        // 05:00 local: the next 4:00 is 23 hours away.
        let until = PauseChoice::UntilTomorrow.until(now + 5 * 3600, 2 * 3600);
        assert_eq!(until - (now + 5 * 3600), 23 * 3600);
    }

    #[test]
    fn restarts_give_up_after_three_in_five_minutes() {
        let mut s = State::default();
        assert!(s.record_restart(1000));
        assert!(s.record_restart(1100));
        assert!(!s.record_restart(1200));
        let mut s = State::default();
        assert!(s.record_restart(1000));
        assert!(s.record_restart(1400));
        assert!(s.record_restart(1800), "old restarts fall out of the window");
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("linkrouter-state-{}", std::process::id()));
        let s = State { pause_until: Some(5), rules_off_after_loop: vec!["a".into()], ..State::default() };
        s.save(&dir).unwrap();
        assert_eq!(State::load(&dir), s);
        fs::write(State::path(&dir), "garbage = [").unwrap();
        assert_eq!(State::load(&dir), State::default());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remaining_time() {
        assert_eq!(describe_remaining(1000 + 61, 1000), "2 min");
        assert_eq!(describe_remaining(1000 + 3700, 1000), "1 h 2 min");
        assert_eq!(describe_remaining(PauseChoice::UntilResumed.until(0, 0), 0), "until resumed");
    }
}
