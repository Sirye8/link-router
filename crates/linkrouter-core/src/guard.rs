//! Stops double clicks from opening a link twice and stops links bouncing
//! between the router and another application.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Route the link normally.
    Route,
    /// The same link arrived moments ago. Ignore this copy.
    Duplicate,
    /// The router handed this link to an application, which sent it back.
    /// Open it in the fallback browser instead.
    Loop,
}

#[derive(Debug)]
pub struct Guard {
    double_click: Duration,
    loop_window: Duration,
    incoming: VecDeque<(Instant, String)>,
    handed_out: VecDeque<(Instant, String)>,
}

impl Default for Guard {
    fn default() -> Self {
        Self::new(Duration::from_millis(500), Duration::from_secs(5))
    }
}

impl Guard {
    pub fn new(double_click: Duration, loop_window: Duration) -> Self {
        Self { double_click, loop_window, incoming: VecDeque::new(), handed_out: VecDeque::new() }
    }

    /// Like `check`, for a link the user clicked in a browser. No application
    /// can send a link that way, so it is never a loop.
    pub fn check_click(&mut self, url: &str, now: Instant) -> Verdict {
        self.handed_out.retain(|(_, u)| u != url);
        self.check(url, now)
    }

    /// Call for every link that arrives, before routing it.
    pub fn check(&mut self, url: &str, now: Instant) -> Verdict {
        self.expire(now);
        if self.handed_out.iter().any(|(_, u)| u == url) {
            self.handed_out.retain(|(_, u)| u != url);
            return Verdict::Loop;
        }
        if self.incoming.iter().any(|(t, u)| u == url && now.duration_since(*t) <= self.double_click) {
            return Verdict::Duplicate;
        }
        self.incoming.push_back((now, url.to_owned()));
        Verdict::Route
    }

    /// Call when a web link was handed to an application that might send it back.
    pub fn handed_out(&mut self, url: &str, now: Instant) {
        self.expire(now);
        self.handed_out.push_back((now, url.to_owned()));
    }

    fn expire(&mut self, now: Instant) {
        while self.incoming.front().is_some_and(|(t, _)| now.duration_since(*t) > self.double_click) {
            self.incoming.pop_front();
        }
        while self.handed_out.front().is_some_and(|(t, _)| now.duration_since(*t) > self.loop_window) {
            self.handed_out.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "https://example.com/a";

    #[test]
    fn double_click_opens_once() {
        let mut g = Guard::default();
        let t = Instant::now();
        assert_eq!(g.check(A, t), Verdict::Route);
        assert_eq!(g.check(A, t + Duration::from_millis(300)), Verdict::Duplicate);
        assert_eq!(g.check(A, t + Duration::from_millis(900)), Verdict::Route);
        assert_eq!(g.check("https://example.com/b", t + Duration::from_millis(950)), Verdict::Route);
    }

    #[test]
    fn a_link_sent_back_is_a_loop_only_once_and_only_soon() {
        let mut g = Guard::default();
        let t = Instant::now();
        g.handed_out(A, t);
        assert_eq!(g.check(A, t + Duration::from_secs(1)), Verdict::Loop);
        assert_eq!(g.check(A, t + Duration::from_secs(2)), Verdict::Route);
        g.handed_out(A, t + Duration::from_secs(3));
        assert_eq!(g.check(A, t + Duration::from_secs(9)), Verdict::Route);
    }

    #[test]
    fn clicking_again_in_a_browser_is_not_a_loop() {
        let mut g = Guard::default();
        let t = Instant::now();
        assert_eq!(g.check_click(A, t), Verdict::Route);
        g.handed_out(A, t);
        assert_eq!(g.check_click(A, t + Duration::from_millis(200)), Verdict::Duplicate);
        assert_eq!(g.check_click(A, t + Duration::from_secs(3)), Verdict::Route);
    }

    #[test]
    fn a_double_click_on_a_jam_link_is_not_a_loop() {
        // Jam links become spotify: addresses and are never handed out as web links.
        let mut g = Guard::default();
        let t = Instant::now();
        assert_eq!(g.check(A, t), Verdict::Route);
        assert_eq!(g.check(A, t + Duration::from_millis(100)), Verdict::Duplicate);
    }
}
