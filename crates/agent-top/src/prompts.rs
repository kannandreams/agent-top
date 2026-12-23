//! `agent-top prompts`: how many prompts the person sent, where, and how long
//! they were, read from the transcripts already on disk.
//!
//! Each adapter measures a prompt as it reads it (`SessionSummary::prompts`)
//! and keeps the size, never the text, so nothing here can print what was
//! typed. Claude Code, Codex and Gemini CLI record prompts in a shape the
//! adapters read; OpenCode and Kodelet are not counted yet, and the report
//! says so. Only transcripts on disk are read: the local store keeps no
//! prompts, so a session whose transcript was deleted is missing.

use crate::report::{date_utc, format_date};
use agent_top_core::Harness;
use agent_top_core::harness::{self, PromptKind, PromptStat, SessionSummary, SpanRetention};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// The harnesses whose adapters measure prompts.
const COUNTED: [Harness; 3] = [Harness::Claude, Harness::Codex, Harness::Gemini];
/// Harnesses with an adapter whose prompts are not measured yet.
const NOT_COUNTED: [Harness; 2] = [Harness::OpenCode, Harness::Kodelet];

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum GroupBy {
    /// One row per project: the last folder of the working directory.
    Project,
    /// One row per harness.
    Harness,
    /// One row per calendar day (UTC) the prompt was sent.
    Day,
    /// One row per hour of the day (UTC) the prompt was sent, 00 to 23.
    Hour,
}

impl GroupBy {
    fn label(self) -> &'static str {
        match self {
            GroupBy::Project => "project",
            GroupBy::Harness => "harness",
            GroupBy::Day => "day",
            GroupBy::Hour => "hour",
        }
    }

    /// Rows in time order read best for a day or an hour; the rest go
    /// busiest first.
    fn chronological(self) -> bool {
        matches!(self, GroupBy::Day | GroupBy::Hour)
    }
}

/// Typed-prompt lengths, in characters, that the length table splits at.
pub(crate) const LENGTHS: [(u32, &str); 5] =
    [(50, "under 50"), (200, "50 to 199"), (1_000, "200 to 999"), (5_000, "1,000 to 4,999"), (u32::MAX, "5,000 and over")];

/// One group's prompts.
#[derive(Debug, Default, Clone)]
struct Group {
    /// The length in characters of each typed prompt, for the median and p90.
    typed_chars: Vec<u32>,
    typed_words: u64,
    commands: u64,
    shell: u64,
    pasted: u64,
    images: u64,
    /// Sessions with at least one prompt in the group, by harness and id.
    sessions: HashSet<(Harness, String)>,
}

impl Group {
    fn add(&mut self, p: &PromptStat, session: &(Harness, String)) {
        match p.kind {
            PromptKind::Typed => {
                self.typed_chars.push(p.chars);
                self.typed_words += u64::from(p.words);
            }
            PromptKind::Command => self.commands += 1,
            PromptKind::Shell => self.shell += 1,
        }
        self.pasted += u64::from(p.pasted);
        self.images += u64::from(p.images);
        self.sessions.insert(session.clone());
    }

    fn typed(&self) -> u64 {
        self.typed_chars.len() as u64
    }

    fn sorted(&self) -> Vec<u32> {
        let mut v = self.typed_chars.clone();
        v.sort_unstable();
        v
    }

    fn total_chars(&self) -> u64 {
        self.typed_chars.iter().map(|&c| u64::from(c)).sum()
    }

    fn mean(&self) -> Option<u64> {
        (!self.typed_chars.is_empty()).then(|| self.total_chars() / self.typed())
    }
}

/// The value at quantile `q` of a sorted list, nearest rank.
pub(crate) fn quantile(sorted: &[u32], q: f64) -> Option<u32> {
    if sorted.is_empty() {
        return None;
    }
    let rank = ((q * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    Some(sorted[rank - 1])
}

pub struct PromptReport {
    since: SystemTime,
    by: GroupBy,
    groups: BTreeMap<String, Group>,
    total: Group,
    scanned: usize,
}

/// One session as the fold sees it.
pub struct Session<'a> {
    pub harness: Harness,
    pub id: String,
    pub project: String,
    pub summary: &'a SessionSummary,
}

/// Read every transcript of the harnesses that measure prompts, written at
/// or after `since`, and count the prompts sent in the window.
pub fn build(since: SystemTime, by: GroupBy) -> PromptReport {
    let mut report = PromptReport::new(since, by);
    for adapter in harness::adapters().into_iter().filter(|a| COUNTED.contains(&a.harness())) {
        let h = adapter.harness();
        for (id, path) in adapter.transcripts() {
            if let Ok(m) = std::fs::metadata(&path).and_then(|md| md.modified())
                && m < since
            {
                continue;
            }
            report.scanned += 1;
            let mut tracker = adapter.open(&path, SpanRetention::Recent);
            if tracker.refresh_all().is_err() {
                continue;
            }
            let summary = tracker.summary();
            let id = summary.session_id.clone().unwrap_or(id);
            report.add(&Session { harness: h, id, project: project_of(summary.cwd.as_deref(), &path), summary });
        }
    }
    report
}

/// The project a session belongs to: the last folder of its working
/// directory. A Claude Code transcript with no `cwd` falls back to its
/// project folder's name, which encodes the path with `-` for `/`, so the
/// last `-` piece stands in; a hyphenated folder name loses its front.
pub fn project_of(cwd: Option<&Path>, transcript: &Path) -> String {
    if let Some(name) = cwd.and_then(Path::file_name) {
        return name.to_string_lossy().into_owned();
    }
    if let Some(cwd) = cwd.filter(|c| !c.as_os_str().is_empty()) {
        return cwd.to_string_lossy().into_owned();
    }
    let key = transcript.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    match key.as_deref().and_then(|k| k.rsplit('-').find(|s| !s.is_empty())) {
        Some(last) if key.as_deref().is_some_and(|k| k.starts_with('-')) => last.to_string(),
        _ => "unknown".into(),
    }
}

impl PromptReport {
    pub fn new(since: SystemTime, by: GroupBy) -> PromptReport {
        PromptReport { since, by, groups: BTreeMap::new(), total: Group::default(), scanned: 0 }
    }

    /// Count a session's prompts sent at or after `since`. A prompt with no
    /// time of its own goes by the session's last activity.
    pub fn add(&mut self, s: &Session) {
        let key = (s.harness, s.id.clone());
        for p in &s.summary.prompts {
            let Some(at) = p.at.or(s.summary.last_activity) else { continue };
            if at < self.since {
                continue;
            }
            let group = match self.by {
                GroupBy::Project => s.project.clone(),
                GroupBy::Harness => s.harness.label().to_string(),
                GroupBy::Day => {
                    let (y, m, d) = date_utc(at);
                    format!("{y:04}-{m:02}-{d:02}")
                }
                GroupBy::Hour => {
                    let secs = at.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    format!("{:02}:00", secs % 86_400 / 3600)
                }
            };
            self.groups.entry(group).or_default().add(p, &key);
            self.total.add(p, &key);
        }
    }

    /// Rows in the order they are shown.
    fn rows(&self) -> Vec<(&String, &Group)> {
        let mut rows: Vec<(&String, &Group)> = self.groups.iter().collect();
        if !self.by.chronological() {
            rows.sort_by(|a, b| {
                let all = |g: &Group| g.typed() + g.commands + g.shell;
                b.1.typed().cmp(&a.1.typed()).then(all(b.1).cmp(&all(a.1))).then(a.0.cmp(b.0))
            });
        }
        rows
    }

    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        let utc = if self.by.chronological() { " (UTC)" } else { "" };
        out.push_str(&format!("agent-top prompts · since {} · by {}{utc}\n\n", format_date(self.since), self.by.label()));
        if self.total.sessions.is_empty() {
            out.push_str("No prompts in this window.\n");
            out.push_str(&self.footer());
            return out;
        }
        let header = format!(
            "{:<22} {:>7} {:>8} {:>6} {:>6} {:>6} {:>7} {:>8} {:>5} {:>5} {:>6} {:>6}\n",
            self.by.label().to_uppercase(),
            "PROMPTS",
            "SESSIONS",
            "AVG",
            "MEDIAN",
            "P90",
            "LONGEST",
            "WORDS",
            "CMDS",
            "SHELL",
            "PASTED",
            "IMAGES"
        );
        out.push_str(&header);
        for (k, g) in self.rows() {
            out.push_str(&row(&crate::format::truncate(k, 22), g));
        }
        out.push_str(&format!("{:-<1$}\n", "", header.trim_end().chars().count()));
        out.push_str(&row("total", &self.total));

        out.push_str("\nPROMPT LENGTH (characters, typed prompts)\n");
        let sorted = self.total.sorted();
        let mut lo = 0;
        let typed = sorted.len().max(1);
        for (hi, label) in LENGTHS {
            let n = sorted.iter().filter(|&&c| c >= lo && c < hi).count();
            let share = n as f64 / typed as f64;
            let bar = "█".repeat((share * 30.0).round() as usize);
            out.push_str(&format!("  {label:<15} {n:>6}  {:>3.0}%  {bar}\n", share * 100.0));
            lo = hi;
        }
        out.push_str(&self.footer());
        out
    }

    fn footer(&self) -> String {
        let not = NOT_COUNTED.iter().map(|h| h.label()).collect::<Vec<_>>().join(" and ");
        format!(
            "\nPROMPTS counts what you typed; CMDS are slash commands and SHELL `!` lines, counted apart.\n\
             AVG, MEDIAN, P90 and LONGEST are typed-prompt lengths in characters; pasted text is included.\n\
             Read {} transcripts from Claude Code, Codex and Gemini CLI; {not} prompts are not counted yet.\n\
             Only sizes are read from a prompt. Its text is not kept or shown.\n",
            self.scanned
        )
    }

    pub fn to_json(&self) -> serde_json::Value {
        let group = |key: Option<&str>, g: &Group| {
            let sorted = g.sorted();
            let mut v = serde_json::json!({
                "prompts": g.typed(),
                "commands": g.commands,
                "shell": g.shell,
                "sessions": g.sessions.len(),
                "pasted": g.pasted,
                "images": g.images,
                "words": g.typed_words,
                "chars": {
                    "total": g.total_chars(),
                    "mean": g.mean(),
                    "median": quantile(&sorted, 0.5),
                    "p90": quantile(&sorted, 0.9),
                    "max": sorted.last(),
                },
            });
            if let Some(k) = key {
                v["key"] = k.into();
            }
            v
        };
        let sorted = self.total.sorted();
        let mut lo = 0;
        let lengths: Vec<serde_json::Value> = LENGTHS
            .iter()
            .map(|&(hi, label)| {
                let n = sorted.iter().filter(|&&c| c >= lo && c < hi).count();
                let v = serde_json::json!({ "label": label, "min_chars": lo, "max_chars": (hi != u32::MAX).then(|| hi - 1), "prompts": n });
                lo = hi;
                v
            })
            .collect();
        serde_json::json!({
            "since": (self.since > UNIX_EPOCH).then(|| crate::report::timestamp_utc(self.since)),
            "by": self.by.label(),
            "groups": self.rows().into_iter().map(|(k, g)| group(Some(k), g)).collect::<Vec<_>>(),
            "total": group(None, &self.total),
            "lengths": lengths,
            "transcripts_read": self.scanned,
            "harnesses_counted": COUNTED.iter().map(|h| h.label()).collect::<Vec<_>>(),
            "harnesses_not_counted": NOT_COUNTED.iter().map(|h| h.label()).collect::<Vec<_>>(),
        })
    }
}

fn row(key: &str, g: &Group) -> String {
    let sorted = g.sorted();
    let n = |v: Option<u32>| v.map(|c| crate::format::tokens(u64::from(c))).unwrap_or_else(|| "-".into());
    let count = |c: u64| if c == 0 { "-".to_string() } else { c.to_string() };
    format!(
        "{:<22} {:>7} {:>8} {:>6} {:>6} {:>6} {:>7} {:>8} {:>5} {:>5} {:>6} {:>6}\n",
        key,
        g.typed(),
        g.sessions.len(),
        n(g.mean().map(|m| m as u32)),
        n(quantile(&sorted, 0.5)),
        n(quantile(&sorted, 0.9)),
        n(sorted.last().copied()),
        crate::format::tokens(g.typed_words),
        count(g.commands),
        count(g.shell),
        count(g.pasted),
        count(g.images),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    /// Where a Claude Code transcript lives, for a project key.
    fn fake_path(dir: &str) -> PathBuf {
        PathBuf::from(format!("/home/u/.claude/projects/{dir}/s.jsonl"))
    }

    fn at(secs: u64) -> Option<SystemTime> {
        Some(UNIX_EPOCH + Duration::from_secs(secs))
    }

    fn summary(prompts: Vec<PromptStat>) -> SessionSummary {
        SessionSummary { prompts, ..Default::default() }
    }

    #[test]
    fn a_project_is_the_last_folder_of_the_working_directory() {
        let p = fake_path("-Users-me-code-agent-top");
        assert_eq!(project_of(Some(Path::new("/Users/me/code/agent-top")), &p), "agent-top");
        // No cwd: the encoded key's last piece, which loses a hyphenated front.
        assert_eq!(project_of(None, &p), "top");
        assert_eq!(project_of(None, Path::new("/tmp/rollout.jsonl")), "unknown");
    }

    #[test]
    fn counts_typed_prompts_apart_from_commands_and_shell_lines() {
        let day = 86_400 * 20_000; // 2024-10-04, a whole day in seconds
        let s = summary(vec![
            PromptStat::measure(at(day + 3_600), PromptKind::Typed, "fix the failing test", 0),
            PromptStat::measure(at(day + 7_200), PromptKind::Typed, &"x".repeat(300), 1),
            PromptStat::measure(at(day + 7_300), PromptKind::Command, "/compact", 0),
            PromptStat::measure(at(day + 7_400), PromptKind::Shell, "git status", 0),
            // Before the window.
            PromptStat::measure(at(day - 10), PromptKind::Typed, "old", 0),
        ]);
        let mut r = PromptReport::new(UNIX_EPOCH + Duration::from_secs(day), GroupBy::Project);
        r.add(&Session { harness: Harness::Claude, id: "a".into(), project: "agent-top".into(), summary: &s });
        let t = &r.total;
        assert_eq!((t.typed(), t.commands, t.shell, t.images, t.sessions.len()), (2, 1, 1, 1, 1));
        assert_eq!(t.typed_words, 5);
        assert_eq!(t.mean(), Some((20 + 300) / 2));
        let j = r.to_json();
        assert_eq!(j["groups"][0]["key"], "agent-top");
        assert_eq!(j["total"]["chars"]["max"], 300);
        assert_eq!(j["lengths"][0]["prompts"], 1, "20 characters is under 50");
        assert_eq!(j["lengths"][2]["prompts"], 1, "300 is in 200 to 999");

        let mut by_hour = PromptReport::new(UNIX_EPOCH, GroupBy::Hour);
        by_hour.add(&Session { harness: Harness::Claude, id: "a".into(), project: "p".into(), summary: &s });
        let keys: Vec<&String> = by_hour.groups.keys().collect();
        assert_eq!(keys, ["01:00", "02:00", "23:00"]);
    }

    #[test]
    fn the_median_and_p90_are_nearest_rank() {
        let v: Vec<u32> = (1..=10).collect();
        assert_eq!(quantile(&v, 0.5), Some(5));
        assert_eq!(quantile(&v, 0.9), Some(9));
        assert_eq!(quantile(&[], 0.5), None);
    }

    #[test]
    fn an_empty_window_says_so() {
        let r = PromptReport::new(UNIX_EPOCH, GroupBy::Project);
        assert!(r.to_plain().contains("No prompts in this window."));
        assert!(r.to_plain().contains("not kept or shown"));
    }
}
