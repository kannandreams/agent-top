//! The Insights views of `agent-top ui` that span sessions (RFC-113): the
//! Context view, and the pairing of timed responses with their context size
//! for the Footprint view. Every figure comes from what `sync` already
//! stored for the context timeline (RFC-110); nothing new is recorded.

use agent_top_store::{Reader, Value};
use anyhow::Result;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, HashMap};

/// Context sizes, in tokens, as the lower bound of each bucket.
pub const BUCKETS: [u64; 6] = [0, 50_000, 100_000, 200_000, 500_000, 1_000_000];
pub const BUCKET_LABELS: [&str; 6] = ["under 50k", "50k–100k", "100k–200k", "200k–500k", "500k–1M", "over 1M"];

/// The bucket a context of `tokens` falls in.
pub fn bucket_of(tokens: u64) -> usize {
    BUCKETS.iter().rposition(|&b| tokens >= b).unwrap_or(0)
}

/// How far a response's context point may come after its inference span
/// ends. A point is written when the reply arrives, so its time is the
/// span's end give or take a few milliseconds.
const PAIR_SLACK_MS: i64 = 2_000;

/// Pairs each inference span, `(started_at, duration_ms)` in time order, with
/// the first context point, `(at, prompt)` in time order, that falls between
/// the span's start and a little after its end. Returns the prompt of each
/// paired span and its duration; a span with no point is left out.
pub fn pair(spans: &[(i64, i64)], points: &[(i64, u64)]) -> Vec<(u64, i64)> {
    let mut out = Vec::new();
    let mut j = 0;
    for &(start, ms) in spans {
        while j < points.len() && points[j].0 < start {
            j += 1;
        }
        if j < points.len() && points[j].0 <= start + ms + PAIR_SLACK_MS {
            out.push((points[j].1, ms));
            j += 1;
        }
    }
    out
}

#[derive(Default, Clone, Copy)]
struct Agent {
    responses: u64,
    reread: u64,
    cache_read: u64,
    peak: u64,
    tool: u64,
    mcp: u64,
    other: u64,
    growth: u64,
    steps: u64,
}

impl Agent {
    fn add(&mut self, o: &Agent) {
        self.responses += o.responses;
        self.reread += o.reread;
        self.cache_read += o.cache_read;
        self.peak = self.peak.max(o.peak);
        self.tool += o.tool;
        self.mcp += o.mcp;
        self.other += o.other;
        self.growth += o.growth;
        self.steps += o.steps;
    }
}

/// A model's or project's sessions: summed timelines, the session count,
/// compactions and each session's peak.
type Group = (Agent, u64, u64, Vec<u64>);

#[derive(Default)]
struct Session {
    harness: String,
    session_id: String,
    model: String,
    project: String,
    window: Option<u64>,
    session_cache_read: u64,
    main: Option<Agent>,
    subs: Agent,
    sub_agents: u64,
    compactions: u64,
}

impl Session {
    fn all(&self) -> Agent {
        let mut a = self.main.unwrap_or_default();
        a.add(&self.subs);
        a
    }

    /// The main agent's largest context, or a subagent's when the main agent
    /// has no timeline.
    fn peak(&self) -> u64 {
        self.main.map(|m| m.peak).unwrap_or(self.subs.peak)
    }
}

pub(crate) fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::Text(t)) => t.clone(),
        _ => String::new(),
    }
}

pub(crate) fn int(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Integer(i)) => (*i).max(0) as u64,
        Some(Value::Real(f)) => f.max(0.0) as u64,
        _ => 0,
    }
}

fn median(mut v: Vec<u64>) -> Option<u64> {
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}

/// The Context view: every session in the filter that has a context
/// timeline, aggregated.
pub fn context(r: &Reader, f: &[Value; 3], filter_s: &str) -> Result<Json> {
    let mut sessions: Vec<Session> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    let q = r.query_with(
        &format!(
            "SELECT s.harness, s.session_id, coalesce(s.model, 'unknown'), coalesce(s.project, 'unknown'), s.context_window, s.cache_read
             FROM counted_sessions s WHERE {filter_s}"
        ),
        f,
    )?;
    for row in &q.rows {
        let s = Session {
            harness: text(row.first()),
            session_id: text(row.get(1)),
            model: text(row.get(2)),
            project: text(row.get(3)),
            window: Some(int(row.get(4))).filter(|w| *w > 0),
            session_cache_read: int(row.get(5)),
            ..Session::default()
        };
        index.insert((s.harness.clone(), s.session_id.clone()), sessions.len());
        sessions.push(s);
    }

    // Each agent's timeline, summed. `step` is the change from the response
    // before; only growth counts towards the rate, since a fall is a
    // compaction.
    let q = r.query_with(
        &format!(
            "WITH s AS (SELECT s.harness, s.session_id FROM counted_sessions s WHERE {filter_s}),
             p AS (SELECT p.harness, p.session_id, p.agent, p.prompt, p.cache_read, p.tool_tokens, p.mcp_tokens, p.other_tokens,
                          p.prompt - lag(p.prompt) OVER (PARTITION BY p.harness, p.session_id, p.agent ORDER BY p.seq) AS step
                   FROM context_points p JOIN s ON s.harness = p.harness AND s.session_id = p.session_id)
             SELECT harness, session_id, agent, count(*), sum(prompt), sum(cache_read), max(prompt),
                    sum(tool_tokens), sum(mcp_tokens), sum(other_tokens), coalesce(sum(max(step, 0)), 0), count(step)
             FROM p GROUP BY 1, 2, 3"
        ),
        f,
    )?;
    for row in &q.rows {
        let Some(&i) = index.get(&(text(row.first()), text(row.get(1)))) else { continue };
        let a = Agent {
            responses: int(row.get(3)),
            reread: int(row.get(4)),
            cache_read: int(row.get(5)),
            peak: int(row.get(6)),
            tool: int(row.get(7)),
            mcp: int(row.get(8)),
            other: int(row.get(9)),
            growth: int(row.get(10)),
            steps: int(row.get(11)),
        };
        let s = &mut sessions[i];
        if text(row.get(2)).is_empty() {
            s.main = Some(a);
        } else {
            s.subs.add(&a);
            s.sub_agents += 1;
        }
    }

    // Compactions: per day, by how they were triggered or found.
    let q = r.query_with(
        &format!(
            "SELECT c.harness, c.session_id, date(c.at / 1000, 'unixepoch'), c.triggered_by, c.detected_by,
                    c.before_tokens, c.after_tokens, c.at >= ?1
             FROM compactions c JOIN counted_sessions s ON s.harness = c.harness AND s.session_id = c.session_id
             WHERE {filter_s}"
        ),
        f,
    )?;
    let mut by_day: BTreeMap<String, [u64; 7]> = BTreeMap::new();
    let mut kinds = [0u64; 4];
    let (mut before, mut after, mut paired) = (0u64, 0u64, 0u64);
    for row in &q.rows {
        if let Some(&i) = index.get(&(text(row.first()), text(row.get(1)))) {
            sessions[i].compactions += 1;
        }
        let kind = match (text(row.get(4)).as_str(), text(row.get(3)).as_str()) {
            ("prompt-halved", _) => 2,
            (_, "auto") => 0,
            (_, "manual") => 1,
            _ => 3,
        };
        kinds[kind] += 1;
        let b = int(row.get(5));
        let a = match row.get(6) {
            Some(Value::Integer(v)) => Some((*v).max(0) as u64),
            _ => None,
        };
        if let Some(a) = a {
            before += b;
            after += a;
            paired += 1;
        }
        let day = text(row.get(2));
        if day.is_empty() || int(row.get(7)) == 0 {
            continue;
        }
        let d = by_day.entry(day).or_default();
        d[kind] += 1;
        d[4] += b;
        if let Some(a) = a {
            d[5] += b;
            d[6] += a;
        }
    }

    // What filled the context before compactions, by tool and MCP server.
    let q = r.query_with(
        &format!(
            "SELECT x.origin, x.name, sum(x.tokens), count(*)
             FROM compaction_sources x JOIN counted_sessions s ON s.harness = x.harness AND s.session_id = x.session_id
             WHERE {filter_s} AND x.origin != 'other'
             GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 12"
        ),
        f,
    )?;
    let sources: Vec<Json> = q
        .rows
        .iter()
        .map(|row| json!({ "origin": text(row.first()), "name": text(row.get(1)), "tokens": int(row.get(2)), "compactions": int(row.get(3)) }))
        .collect();

    // Totals, coverage and the peak buckets.
    let mut total = Agent::default();
    let mut main = Agent::default();
    let mut subs = Agent::default();
    let mut sub_agents = 0u64;
    let mut coverage: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut peaks = [[0u64; 2]; 6];
    let mut all_peaks = Vec::new();
    let mut window = (0u64, 0u64, Vec::new());
    let (mut cr_usd, mut uncached_usd, mut unpriced) = (0.0f64, 0.0f64, 0u64);
    let mut groups: [BTreeMap<String, Group>; 2] = Default::default();
    for s in &sessions {
        let c = coverage.entry(s.harness.clone()).or_default();
        c.0 += 1;
        let has = s.main.is_some() || s.sub_agents > 0;
        if !has {
            continue;
        }
        c.1 += 1;
        let all = s.all();
        total.add(&all);
        if let Some(m) = s.main {
            main.add(&m);
        }
        subs.add(&s.subs);
        sub_agents += s.sub_agents;
        let peak = s.peak();
        all_peaks.push(peak);
        let b = &mut peaks[bucket_of(peak)];
        b[0] += 1;
        b[1] += u64::from(s.compactions > 0);
        if let Some(w) = s.window {
            window.0 += 1;
            window.1 += u64::from(peak * 10 >= w * 9);
            window.2.push(peak * 100 / w);
        }
        match agent_top_core::pricing::price_for(&s.model) {
            Some(p) => {
                cr_usd += s.session_cache_read as f64 * p.cache_read / 1e6;
                uncached_usd += s.session_cache_read as f64 * p.input / 1e6;
            }
            None => unpriced += s.session_cache_read,
        }
        for (g, k) in groups.iter_mut().zip([&s.model, &s.project]) {
            let e = g.entry(k.clone()).or_default();
            e.0.add(&all);
            e.1 += 1;
            e.2 += s.compactions;
            e.3.push(peak);
        }
    }
    let group_json = |g: &BTreeMap<String, Group>| -> Json {
        let mut v: Vec<_> = g.iter().collect();
        v.sort_by(|a, b| b.1.0.reread.cmp(&a.1.0.reread).then(a.0.cmp(b.0)));
        Json::Array(
            v.into_iter()
                .take(12)
                .map(|(name, (a, n, comps, peaks))| {
                    json!({
                        "name": name, "sessions": n, "responses": a.responses, "reread": a.reread,
                        "median_peak": median(peaks.clone()), "peak": a.peak,
                        "growth": (a.steps > 0).then(|| a.growth as f64 / a.steps as f64),
                        "compactions": comps,
                        "responses_per_compaction": (*comps > 0).then(|| a.responses as f64 / *comps as f64),
                        "cache_share": (a.reread > 0).then(|| a.cache_read as f64 / a.reread as f64),
                    })
                })
                .collect(),
        )
    };
    let mut top: Vec<&Session> = sessions.iter().filter(|s| s.main.is_some() || s.sub_agents > 0).collect();
    top.sort_by_key(|s| std::cmp::Reverse(s.all().reread));
    let top: Vec<Json> = top
        .into_iter()
        .take(10)
        .map(|s| {
            let a = s.all();
            json!({
                "harness": s.harness, "session_id": s.session_id, "model": s.model, "project": s.project,
                "responses": a.responses, "reread": a.reread, "peak": s.peak(), "window": s.window,
                "compactions": s.compactions, "subagents": s.sub_agents,
                "tool": a.tool, "mcp": a.mcp, "other": a.other,
            })
        })
        .collect();

    Ok(json!({
        "sessions": sessions.len(),
        "with_timeline": coverage.values().map(|c| c.1).sum::<u64>(),
        "coverage": coverage.iter().map(|(h, (n, t))| json!({ "harness": h, "sessions": n, "with_timeline": t })).collect::<Vec<_>>(),
        "totals": {
            "responses": total.responses, "reread": total.reread, "cache_read": total.cache_read, "peak": total.peak,
            "median_peak": median(all_peaks),
            "tool": total.tool, "mcp": total.mcp, "other": total.other,
            "growth": (total.steps > 0).then(|| total.growth as f64 / total.steps as f64),
        },
        "agents": {
            "main": { "responses": main.responses, "reread": main.reread },
            "subagents": { "responses": subs.responses, "reread": subs.reread, "agents": sub_agents },
        },
        "compactions": {
            "total": kinds.iter().sum::<u64>(), "auto": kinds[0], "manual": kinds[1], "inferred": kinds[2], "other": kinds[3],
            "sessions": sessions.iter().filter(|s| s.compactions > 0).count(),
            "before_tokens": before, "after_tokens": after, "with_after": paired,
        },
        "by_day": by_day.iter().map(|(d, v)| json!({
            "day": d, "auto": v[0], "manual": v[1], "inferred": v[2], "other": v[3],
            "before_tokens": v[4], "paired_before": v[5], "after_tokens": v[6],
        })).collect::<Vec<_>>(),
        "peaks": peaks.iter().zip(BUCKET_LABELS).map(|(p, l)| json!({ "bucket": l, "sessions": p[0], "compacted": p[1] })).collect::<Vec<_>>(),
        "window": {
            "sessions": window.0, "near_full": window.1, "median_pct": median(window.2),
        },
        "reread_cost": { "cache_read_usd": cr_usd, "uncached_usd": uncached_usd, "unpriced_tokens": unpriced },
        "sources": sources,
        "by_model": group_json(&groups[0]),
        "by_project": group_json(&groups[1]),
        "top_sessions": top,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_take_their_lower_bound() {
        assert_eq!(bucket_of(0), 0);
        assert_eq!(bucket_of(49_999), 0);
        assert_eq!(bucket_of(50_000), 1);
        assert_eq!(bucket_of(250_000), 3);
        assert_eq!(bucket_of(1_000_000), 5);
        assert_eq!(bucket_of(9_000_000), 5);
    }

    #[test]
    fn a_span_pairs_with_the_point_written_when_it_ends() {
        // A point at the span's end (Claude Code), one at its start (the demo),
        // one too late and a span with none.
        let spans = [(1_000, 500), (2_000, 400), (5_000, 100), (9_000, 100)];
        let points = [(1_503, 10), (2_000, 20), (8_500, 30)];
        assert_eq!(pair(&spans, &points), vec![(10, 500), (20, 400)]);
    }

    #[test]
    fn a_point_is_used_once() {
        let spans = [(1_000, 500), (1_100, 500)];
        let points = [(1_500, 10)];
        assert_eq!(pair(&spans, &points), vec![(10, 500)]);
    }
}
