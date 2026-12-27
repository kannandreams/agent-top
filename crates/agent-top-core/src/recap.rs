//! A calendar of whole sessions, dated by their last recorded UTC activity.
//! An empty day means no session was found, including where logs have expired.

use crate::{TokenUsage, harness::days_from_civil};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Recap {
    pub year: u16,
    pub start: SystemTime,
    /// Session counts indexed from January 1.
    pub days: Vec<u64>,
    pub by_harness: BTreeMap<String, u64>,
    pub usage: TokenUsage,
    pub tool_calls: u64,
    pub tool_calls_lower_bound: bool,
}

impl Recap {
    pub fn new(year: u16) -> Option<Self> {
        if !(1970..=9999).contains(&year) {
            return None;
        }
        let first = days_from_civil(year.into(), 1, 1);
        let end = days_from_civil(i64::from(year) + 1, 1, 1);
        Some(Self {
            year,
            start: UNIX_EPOCH + Duration::from_secs(first as u64 * 86_400),
            days: vec![0; (end - first) as usize],
            by_harness: BTreeMap::new(),
            usage: TokenUsage::default(),
            tool_calls: 0,
            tool_calls_lower_bound: false,
        })
    }

    /// Returns whether this session fell within the year.
    pub fn add(&mut self, at: SystemTime, harness: &str, usage: &TokenUsage, calls: u64, lower_bound: bool) -> bool {
        let Ok(elapsed) = at.duration_since(self.start) else { return false };
        let Some(day) = self.days.get_mut((elapsed.as_secs() / 86_400) as usize) else { return false };
        *day += 1;
        *self.by_harness.entry(harness.to_owned()).or_default() += 1;
        self.usage.add(usage);
        self.tool_calls += calls;
        self.tool_calls_lower_bound |= lower_bound;
        true
    }

    pub fn sessions(&self) -> u64 {
        self.days.iter().sum()
    }

    pub fn active_days(&self) -> usize {
        self.days.iter().filter(|&&n| n > 0).count()
    }

    pub fn longest_streak(&self) -> usize {
        self.days.split(|&n| n == 0).map(<[u64]>::len).max().unwrap_or(0)
    }

    /// First day to reach the highest session count.
    pub fn peak(&self) -> Option<(usize, u64)> {
        self.days.iter().copied().enumerate().rev().filter(|&(_, n)| n > 0).max_by_key(|&(_, n)| n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::parse_rfc3339_utc;

    #[test]
    fn a_partial_year_counts_only_observed_days_and_preserves_floors() {
        let mut r = Recap::new(2026).unwrap();
        assert_eq!(r.peak(), None);
        assert_eq!(r.longest_streak(), 0);
        let usage = TokenUsage { input: 10, output: 3, ..Default::default() };
        let mut add = |when, floor| r.add(parse_rfc3339_utc(when).unwrap(), "codex", &usage, 2, floor);
        assert!(!add("2025-12-31T23:59:59Z", false));
        assert!(add("2026-01-01T00:00:00Z", false));
        assert!(add("2026-01-02T00:00:00Z", true));
        assert!(add("2026-01-02T20:00:00Z", false));
        assert!(add("2026-12-31T23:59:59Z", false));
        assert!(!add("2027-01-01T00:00:00Z", false));
        assert_eq!(r.peak(), Some((1, 2)));
        assert_eq!((r.sessions(), r.active_days(), r.longest_streak()), (4, 3, 2));
        assert_eq!(r.by_harness["codex"], 4);
        assert_eq!((r.usage.total(), r.tool_calls, r.tool_calls_lower_bound), (52, 8, true));
    }

    #[test]
    fn leap_day_counts_towards_a_streak() {
        let mut r = Recap::new(2024).unwrap();
        for day in ["02-28", "02-29", "03-01"] {
            let at = parse_rfc3339_utc(&format!("2024-{day}T12:00:00Z")).unwrap();
            r.add(at, "claude", &TokenUsage::default(), 0, false);
        }
        assert_eq!(r.days.len(), 366);
        assert_eq!(r.longest_streak(), 3);
        assert_eq!(r.peak(), Some((58, 1)));
    }
}
