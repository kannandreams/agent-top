//! The Prompts view of `agent-top ui`: how many prompts the person sent, in
//! which project, when, and how long they were, from the `prompts` table
//! `sync` fills. The table holds sizes only, so nothing here can show what
//! was typed. The same length buckets and percentiles as `agent-top prompts`.

use crate::insights::{int, text};
use crate::prompts::{LENGTHS, quantile};
use agent_top_store::{Reader, Value};
use anyhow::Result;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashSet};

/// One stored prompt, joined to its session.
#[derive(Debug, Clone)]
pub struct Row {
    pub harness: String,
    pub session_id: String,
    /// The project as the view names it: the last folder of the working directory.
    pub project: String,
    /// Milliseconds since the epoch.
    pub at: i64,
    pub kind: String,
    pub chars: u32,
    pub words: u64,
    pub images: u64,
    pub pasted: bool,
}

#[derive(Default)]
struct Group {
    chars: Vec<u32>,
    words: u64,
    commands: u64,
    shell: u64,
    pasted: u64,
    images: u64,
    sessions: HashSet<(String, String)>,
}

impl Group {
    fn add(&mut self, r: &Row) {
        match r.kind.as_str() {
            "command" => self.commands += 1,
            "shell" => self.shell += 1,
            _ => {
                self.chars.push(r.chars);
                self.words += r.words;
            }
        }
        self.pasted += u64::from(r.pasted);
        self.images += r.images;
        self.sessions.insert((r.harness.clone(), r.session_id.clone()));
    }

    fn to_json(&self, key: Option<(&str, &str)>) -> Json {
        let mut sorted = self.chars.clone();
        sorted.sort_unstable();
        let total: u64 = sorted.iter().map(|&c| u64::from(c)).sum();
        let mut v = json!({
            "prompts": sorted.len(),
            "commands": self.commands,
            "shell": self.shell,
            "sessions": self.sessions.len(),
            "words": self.words,
            "pasted": self.pasted,
            "images": self.images,
            "chars": total,
            "mean": (!sorted.is_empty()).then(|| total / sorted.len() as u64),
            "median": quantile(&sorted, 0.5),
            "p90": quantile(&sorted, 0.9),
            "max": sorted.last(),
        });
        if let Some((k, name)) = key {
            v[k] = name.into();
        }
        v
    }

    fn all(&self) -> u64 {
        self.chars.len() as u64 + self.commands + self.shell
    }
}

/// The last folder of a working directory, else the stored project's last
/// part, else `unknown`.
pub fn project_label(cwd: &str, project: &str) -> String {
    let last = |s: &str| s.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|p| !p.is_empty()).map(str::to_string);
    last(cwd).or_else(|| last(project)).unwrap_or_else(|| "unknown".into())
}

/// The Prompts view's figures from rows, with days and hours shifted by
/// `tz_min` minutes east of UTC. `coverage` is each harness's session count
/// in the filter and how many of those have prompts stored.
pub fn aggregate(rows: &[Row], tz_min: i64, coverage: Vec<(String, u64, u64)>) -> Json {
    let mut total = Group::default();
    let mut by_project: BTreeMap<&str, Group> = BTreeMap::new();
    let mut by_harness: BTreeMap<&str, Group> = BTreeMap::new();
    // Per local day: typed prompts, commands, shell lines.
    let mut by_day: BTreeMap<i64, [u64; 3]> = BTreeMap::new();
    // Monday first, then each local hour.
    let mut heat = [[0u64; 24]; 7];
    for r in rows {
        total.add(r);
        by_project.entry(&r.project).or_default().add(r);
        by_harness.entry(&r.harness).or_default().add(r);
        let local = r.at.div_euclid(1000) + tz_min * 60;
        let day = local.div_euclid(86_400);
        let k = match r.kind.as_str() {
            "command" => 1,
            "shell" => 2,
            _ => 0,
        };
        by_day.entry(day).or_default()[k] += 1;
        // 1970-01-01 was a Thursday: day 0 is weekday 3 counting from Monday.
        let weekday = (day + 3).rem_euclid(7) as usize;
        heat[weekday][(local.rem_euclid(86_400) / 3600) as usize] += 1;
    }
    let ranked = |m: BTreeMap<&str, Group>, key: &str| {
        let mut v: Vec<(&str, Group)> = m.into_iter().collect();
        v.sort_by(|a, b| b.1.chars.len().cmp(&a.1.chars.len()).then(b.1.all().cmp(&a.1.all())).then(a.0.cmp(b.0)));
        v.iter().map(|(k, g)| g.to_json(Some((key, k)))).collect::<Vec<_>>()
    };
    let mut lo = 0;
    let lengths: Vec<Json> = LENGTHS
        .iter()
        .map(|&(hi, label)| {
            let n = total.chars.iter().filter(|&&c| c >= lo && c < hi).count();
            lo = hi;
            json!({ "label": label, "prompts": n })
        })
        .collect();
    let day_label = |d: i64| {
        let (y, m, dd) = crate::report::civil_from_days(d);
        format!("{y:04}-{m:02}-{dd:02}")
    };
    let mut totals = total.to_json(None);
    totals["active_days"] = by_day.len().into();
    json!({
        "tz": tz_min,
        "totals": totals,
        "coverage": coverage.iter().map(|(h, n, w)| json!({ "harness": h, "sessions": n, "with_prompts": w })).collect::<Vec<_>>(),
        "lengths": lengths,
        "by_project": ranked(by_project, "project"),
        "by_harness": ranked(by_harness, "harness"),
        "by_day": by_day.iter().map(|(d, c)| json!({ "day": day_label(*d), "prompts": c[0], "commands": c[1], "shell": c[2] })).collect::<Vec<_>>(),
        "heatmap": heat.iter().map(|h| h.to_vec()).collect::<Vec<_>>(),
    })
}

/// `/api/prompts`: the prompts of every session in the filter, sent at or
/// after its start. `tz_min` is the browser's offset from UTC, in minutes east.
/// Unlike the cost views this reads `sessions`, not `counted_sessions`: a
/// prompt the agent never answered (a slash command before quitting) was
/// still sent, and `agent-top prompts` counts it too.
pub fn prompts(r: &Reader, f: &[Value; 3], filter_s: &str, tz_min: i64) -> Result<Json> {
    let q = r.query_with(
        &format!(
            "SELECT s.harness, s.session_id, coalesce(s.cwd, ''), coalesce(s.project, ''), coalesce(p.at, s.last_activity),
                    p.kind, p.chars, p.words, p.images, p.pasted
             FROM prompts p JOIN sessions s ON s.harness = p.harness AND s.session_id = p.session_id
             WHERE {filter_s} AND coalesce(p.at, s.last_activity) >= ?1"
        ),
        f,
    )?;
    let rows: Vec<Row> = q
        .rows
        .iter()
        .map(|row| Row {
            harness: text(row.first()),
            session_id: text(row.get(1)),
            project: project_label(&text(row.get(2)), &text(row.get(3))),
            at: int(row.get(4)) as i64,
            kind: text(row.get(5)),
            chars: u32::try_from(int(row.get(6))).unwrap_or(u32::MAX),
            words: int(row.get(7)),
            images: int(row.get(8)),
            pasted: int(row.get(9)) > 0,
        })
        .collect();
    let cov = r.query_with(
        &format!(
            "SELECT s.harness, count(*),
                    sum(EXISTS (SELECT 1 FROM prompts p WHERE p.harness = s.harness AND p.session_id = s.session_id))
             FROM counted_sessions s WHERE {filter_s} GROUP BY 1 ORDER BY 2 DESC"
        ),
        f,
    )?;
    let coverage = cov.rows.iter().map(|row| (text(row.first()), int(row.get(1)), int(row.get(2)))).collect();
    Ok(aggregate(&rows, tz_min, coverage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(project: &str, at: i64, kind: &str, chars: u32) -> Row {
        Row {
            harness: "claude".into(),
            session_id: project.into(),
            project: project.into(),
            at,
            kind: kind.into(),
            chars,
            words: 2,
            images: 0,
            pasted: false,
        }
    }

    #[test]
    fn the_project_is_the_last_folder() {
        assert_eq!(project_label("/home/u/code/shop", "code/shop"), "shop");
        assert_eq!(project_label("/home/u/code/shop/", ""), "shop");
        assert_eq!(project_label("", "acme/api"), "api");
        assert_eq!(project_label("", ""), "unknown");
    }

    #[test]
    fn counts_by_project_day_and_local_hour() {
        // 2026-12-21 is a Monday; 23:30 UTC on it.
        let monday_2330 = 1_797_895_800_000;
        let rows = [
            row("shop", monday_2330, "typed", 40),
            row("shop", monday_2330 + 60_000, "typed", 400),
            row("shop", monday_2330 + 120_000, "command", 8),
            row("blog", monday_2330, "typed", 10),
        ];
        let utc = aggregate(&rows, 0, vec![("claude".into(), 2, 2)]);
        assert_eq!(utc["totals"]["prompts"], 3);
        assert_eq!(utc["totals"]["commands"], 1);
        assert_eq!(utc["totals"]["max"], 400);
        assert_eq!(utc["by_project"][0]["project"], "shop", "the busiest first");
        assert_eq!(utc["by_project"][0]["median"], 40);
        assert_eq!(utc["by_day"][0]["day"], "2026-12-21");
        assert_eq!(utc["heatmap"][0][23], 4, "Monday, 23:00");
        assert_eq!(utc["lengths"][0]["prompts"], 2, "40 and 10 are under 50");

        // An hour east of UTC, the same prompts were sent on Tuesday at 00:30.
        let east = aggregate(&rows, 60, vec![]);
        assert_eq!(east["by_day"][0]["day"], "2026-12-22");
        assert_eq!(east["heatmap"][1][0], 4);
        assert_eq!(east["totals"]["active_days"], 1);
    }
}
