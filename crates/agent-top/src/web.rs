//! `agent-top ui`: a read-only web view of the local store (DEC-027).
//!
//! One page and a small JSON API, both served from the address the command
//! binds, `127.0.0.1:4320` unless `--addr` says otherwise. The page, its
//! stylesheet and script are compiled into the binary; nothing is fetched
//! from anywhere else. Every API request opens the store with the read-only
//! `Reader`, so the view shows the latest sync and cannot change the file.

use agent_top_core::energy::Range;
use agent_top_core::footprint::{self, Activity, Footprint};
use agent_top_core::model::TokenUsage;
use agent_top_store::{QueryResult, Reader, Value};
use anyhow::{Result, anyhow};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const APP_CSS: &str = include_str!("../web/app.css");
const FAVICON: &str = include_str!("../web/favicon.svg");
// The docs site's two faces (SIL OFL 1.1, licences beside them), so the page
// loads nothing from anywhere else.
const GEIST: &[u8] = include_bytes!("../web/fonts/Geist.woff2");
const JETBRAINS_MONO: &[u8] = include_bytes!("../web/fonts/JetBrainsMono.woff2");

/// The default address: loopback, so only this machine can open it.
pub const DEFAULT_ADDR: &str = "127.0.0.1:4320";

/// Sessions that count, in the window, for one harness and one project or
/// all of them. A session with no project is filtered as `unknown`, the name
/// the groups give it.
const FILTER: &str = "last_activity >= ?1 AND (?2 = '' OR harness = ?2) AND (?3 = '' OR coalesce(project, 'unknown') = ?3)";
/// The same, on `counted_sessions` joined as `s`.
const FILTER_S: &str = "s.last_activity >= ?1 AND (?2 = '' OR s.harness = ?2) AND (?3 = '' OR coalesce(s.project, 'unknown') = ?3)";

/// The answer to one request.
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Reply {
    fn json(v: Json) -> Reply {
        Reply { status: 200, content_type: "application/json", body: v.to_string().into_bytes() }
    }

    fn text(status: u16, msg: impl Into<String>) -> Reply {
        Reply { status, content_type: "text/plain; charset=utf-8", body: msg.into().into_bytes() }
    }

    fn asset(content_type: &'static str, body: &str) -> Reply {
        Reply::bytes(content_type, body.as_bytes())
    }

    fn bytes(content_type: &'static str, body: &[u8]) -> Reply {
        Reply { status: 200, content_type, body: body.to_vec() }
    }
}

/// Bind and serve until the process is stopped.
pub fn run(addr: &str, db: PathBuf) -> Result<()> {
    // Fail before binding when there is nothing to show.
    Reader::open(&db)?;
    let server = tiny_http::Server::http(addr).map_err(|e| anyhow!("cannot listen on {addr}: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(0);
    println!("agent-top ui at http://{addr}/ reading {}", db.display());
    for req in server.incoming_requests() {
        let host = req.headers().iter().find(|h| h.field.equiv("Host")).map(|h| h.value.as_str().to_string());
        let get = *req.method() == tiny_http::Method::Get;
        let reply = handle(get, req.url(), host.as_deref(), addr, port, &db);
        let mut resp = tiny_http::Response::from_data(reply.body).with_status_code(reply.status);
        for (k, v) in headers(reply.content_type) {
            resp.add_header(tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("a valid header"));
        }
        let _ = req.respond(resp);
    }
    Ok(())
}

fn headers(content_type: &str) -> [(&'static str, String); 6] {
    [
        ("Content-Type", content_type.to_string()),
        (
            "Content-Security-Policy",
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; \
             base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
                .into(),
        ),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Referrer-Policy", "no-referrer".into()),
        ("X-Frame-Options", "DENY".into()),
        ("Cache-Control", "no-store".into()),
    ]
}

/// Whether a request's `Host` names this server: the bound address, or a
/// loopback name on its port. Anything else is a page elsewhere trying to
/// reach the API under another name (DNS rebinding).
pub fn host_allowed(host: Option<&str>, addr: &str, port: u16) -> bool {
    let Some(host) = host else { return false };
    let host = host.to_ascii_lowercase();
    host == addr.to_ascii_lowercase() || ["127.0.0.1", "localhost", "[::1]"].iter().any(|h| host == format!("{h}:{port}"))
}

/// Route one request. Separate from the socket so tests can call it.
pub fn handle(get: bool, url: &str, host: Option<&str>, addr: &str, port: u16, db: &Path) -> Reply {
    if !host_allowed(host, addr, port) {
        return Reply::text(403, "unexpected Host header");
    }
    if !get {
        return Reply::text(405, "the view is read-only; only GET");
    }
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    match path {
        "/" | "/index.html" => Reply::asset("text/html; charset=utf-8", INDEX_HTML),
        "/app.js" => Reply::asset("text/javascript; charset=utf-8", APP_JS),
        "/app.css" => Reply::asset("text/css; charset=utf-8", APP_CSS),
        "/favicon.svg" => Reply::asset("image/svg+xml", FAVICON),
        "/fonts/Geist.woff2" => Reply::bytes("font/woff2", GEIST),
        "/fonts/JetBrainsMono.woff2" => Reply::bytes("font/woff2", JETBRAINS_MONO),
        p if p.starts_with("/api/") => match api(&p[5..], &Params::parse(query), db) {
            Ok(Some(v)) => Reply::json(v),
            Ok(None) => Reply::text(404, "not found"),
            Err(e) => Reply::text(500, format!("{e:#}")),
        },
        _ => Reply::text(404, "not found"),
    }
}

/// The query string, decoded.
pub struct Params(Vec<(String, String)>);

impl Params {
    pub fn parse(q: &str) -> Params {
        Params(
            q.split('&')
                .filter(|kv| !kv.is_empty())
                .map(|kv| {
                    let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                    (decode(k), decode(v))
                })
                .collect(),
        )
    }

    fn get(&self, key: &str) -> &str {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }

    /// `since` in milliseconds since the epoch, the harness and the project
    /// ('' for all), as `?1`, `?2` and `?3` of [`FILTER`].
    fn filter(&self) -> [Value; 3] {
        self.filter_from(self.since())
    }

    /// The same filter from another start.
    fn filter_from(&self, since: i64) -> [Value; 3] {
        [Value::Integer(since), Value::Text(self.get("harness").to_string()), Value::Text(self.get("project").to_string())]
    }

    fn since(&self) -> i64 {
        self.get("since").parse().unwrap_or(0)
    }
}

/// Percent-decoding for a query string, with `+` as a space.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn rows(r: QueryResult) -> Json {
    crate::sql::to_json(&r)
}

fn api(route: &str, p: &Params, db: &Path) -> Result<Option<Json>> {
    let r = Reader::open(db)?;
    let f = p.filter();
    let v = match route {
        "meta" => {
            let one = |sql: &str| -> Result<Json> { Ok(rows(r.query(sql)?).get(0).cloned().unwrap_or(Json::Null)) };
            json!({
                "store": db.to_string_lossy(),
                "counts": one("SELECT count(*) AS sessions FROM counted_sessions")?,
                "last_sync": one("SELECT max(synced_at) AS at FROM sources")?,
                "last_received": one("SELECT max(received_at) AS at FROM telemetry_spans")?,
                "harnesses": rows(r.query("SELECT DISTINCT harness FROM counted_sessions ORDER BY 1")?),
                "projects": rows(r.query(
                    "SELECT coalesce(project, 'unknown') AS project, count(*) AS sessions FROM counted_sessions
                     GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 200"
                )?),
                "first_activity": one("SELECT min(last_activity) AS at FROM counted_sessions")?,
                "energy": energy_meta(agent_top_core::energy::table()),
            })
        }
        "overview" => json!({
            "totals": rows(r.query_with(
                &format!(
                    "SELECT count(*) AS sessions, coalesce(sum(tokens), 0) AS tokens, coalesce(sum(cost_usd), 0) AS cost_usd,
                            coalesce(sum(unpriced_tokens), 0) AS unpriced_tokens, coalesce(sum(cache_read), 0) AS cache_read,
                            coalesce(sum(input + cache_write_5m + cache_write_1h + cache_write_unsplit + cache_read), 0) AS prompt,
                            coalesce(sum(turns), 0) AS turns, coalesce(sum(tool_calls), 0) AS tool_calls
                     FROM counted_sessions WHERE {FILTER}"
                ),
                &f,
            )?)
            .get(0)
            .cloned(),
            "by_day": rows(r.query_with(
                &format!(
                    "SELECT date(last_activity / 1000, 'unixepoch') AS day, harness, sum(cost_usd) AS cost_usd,
                            sum(tokens) AS tokens, count(*) AS sessions
                     FROM counted_sessions WHERE {FILTER} GROUP BY 1, 2 ORDER BY 1, 2"
                ),
                &f,
            )?),
            "by_project": rows(r.query_with(
                &format!(
                    "SELECT coalesce(project, 'unknown') AS name, sum(cost_usd) AS cost_usd, sum(tokens) AS tokens, count(*) AS sessions
                     FROM counted_sessions WHERE {FILTER} GROUP BY 1 ORDER BY 2 DESC, 3 DESC LIMIT 10"
                ),
                &f,
            )?),
            // How many sessions in the range compacted, and how often.
            "compactions": rows(r.query_with(
                &format!(
                    "SELECT count(*) AS compactions, count(DISTINCT s.harness || ' ' || s.session_id) AS sessions,
                            coalesce(sum(c.detected_by = 'prompt-halved'), 0) AS inferred
                     FROM compactions c JOIN counted_sessions s ON s.harness = c.harness AND s.session_id = c.session_id
                     WHERE {}",
                    FILTER_S
                ),
                &f,
            )?)
            .get(0)
            .cloned(),
            "by_model": rows(r.query_with(
                &format!(
                    "SELECT coalesce(model, 'unknown') AS name, sum(cost_usd) AS cost_usd, sum(tokens) AS tokens, count(*) AS sessions,
                            sum(unpriced_tokens) AS unpriced_tokens
                     FROM counted_sessions WHERE {FILTER} GROUP BY 1 ORDER BY 2 DESC, 3 DESC LIMIT 10"
                ),
                &f,
            )?),
        }),
        // The groups `agent-top report` prints, with every token column. The
        // grouping comes from a fixed list, never from the query string.
        "report" => {
            let (key, order) = match p.get("by") {
                "model" => ("coalesce(model, 'unknown')", "cost_usd DESC, tokens DESC"),
                "project" => ("coalesce(project, 'unknown')", "cost_usd DESC, tokens DESC"),
                "day" => ("date(last_activity / 1000, 'unixepoch')", "name DESC"),
                _ => ("harness", "cost_usd DESC, tokens DESC"),
            };
            let mut groups = rows(r.query_with(
                &format!(
                    "SELECT {key} AS name, count(*) AS sessions, sum(turns) AS turns, sum(tool_calls) AS tool_calls,
                            sum(input) AS input, sum(cache_write_5m + cache_write_1h + cache_write_unsplit) AS cache_write,
                            sum(cache_read) AS cache_read, sum(output) AS output, sum(tokens) AS tokens,
                            sum(cost_usd) AS cost_usd, sum(unpriced_tokens) AS unpriced_tokens
                     FROM counted_sessions WHERE {FILTER} GROUP BY 1 ORDER BY {order} LIMIT 1000"
                ),
                &f,
            )?);
            // Each group's footprint (RFC-112), session by session: a group
            // by harness or day mixes models and methods. A day is the
            // session's last activity, as in the rows above.
            let mut fp: HashMap<String, Footprint> = HashMap::new();
            for row in footprint_rows(&r, &f)? {
                let name = match p.get("by") {
                    "model" => row.model.clone().unwrap_or_else(|| "unknown".into()),
                    "project" => row.project.clone().unwrap_or_else(|| "unknown".into()),
                    "day" => day_of(row.last_activity),
                    _ => row.harness.clone(),
                };
                fp.entry(name).or_default().add(&row.f);
            }
            if let Json::Array(list) = &mut groups {
                for g in list {
                    let name = g["name"].as_str().unwrap_or_default().to_string();
                    g["footprint"] = fp.get(&name).copied().unwrap_or_default().to_json();
                }
            }
            groups
        }
        "footprint" => footprint_api(&r, p)?,
        // The Context view of Insights (RFC-113), across sessions.
        "contexts" => crate::insights::context(&r, &f, FILTER_S)?,
        // The Prompts view: counts and sizes, in the browser's time zone,
        // which it sends as minutes east of UTC.
        "prompts" => crate::prompt_insights::prompts(&r, &f, FILTER_S, p.get("tz").parse::<i64>().unwrap_or(0).clamp(-14 * 60, 14 * 60))?,
        "tools" => rows(r.query_with(
            &format!(
                "WITH ranked AS (
                    SELECT p.name, p.duration_ms, p.error,
                           row_number() OVER (PARTITION BY p.name ORDER BY p.duration_ms) AS rank,
                           count(*) OVER (PARTITION BY p.name) AS n
                    FROM spans p JOIN counted_sessions s ON s.harness = p.harness AND s.session_id = p.session_id
                    WHERE p.kind = 'tool' AND p.duration_ms IS NOT NULL AND {}
                 )
                 SELECT name, max(n) AS calls, sum(error) AS errors,
                        min(CASE WHEN rank >= 0.5 * n THEN duration_ms END) AS p50_ms,
                        min(CASE WHEN rank >= 0.95 * n THEN duration_ms END) AS p95_ms,
                        max(duration_ms) AS max_ms
                 FROM ranked GROUP BY name ORDER BY calls DESC LIMIT 25",
                FILTER_S
            ),
            &f,
        )?),
        "mcp" => rows(r.query_with(
            &format!(
                "SELECT m.server, count(*) AS sessions, sum(m.calls) AS calls, sum(m.errors) AS errors, max(m.last_call_at) AS last_call_at
                 FROM mcp_calls m JOIN counted_sessions s ON s.harness = m.harness AND s.session_id = m.session_id
                 WHERE {} GROUP BY 1 ORDER BY 3 DESC",
                FILTER_S
            ),
            &f,
        )?),
        "sessions" => rows(r.query_with(
            &format!(
                "SELECT harness, session_id, project, model, started_at, last_activity, tokens, cost_usd, unpriced_tokens,
                        turns, tool_calls, attribution,
                        (SELECT count(*) FROM subagents m
                         WHERE m.harness = s.harness AND m.session_id = s.session_id) AS subagents
                 FROM counted_sessions s WHERE {FILTER} ORDER BY last_activity DESC LIMIT 200"
            ),
            &f,
        )?),
        "session" => {
            let key = [Value::Text(p.get("harness").to_string()), Value::Text(p.get("id").to_string())];
            let session = rows(r.query_with(
                "SELECT harness, session_id, project, cwd, model, harness_version, attribution, started_at, last_activity,
                        tokens, input, cache_write_5m, cache_write_1h, cache_write_unsplit, cache_read, output, cost_usd,
                        unpriced_tokens, price_source, harness_cost_usd, turns, subagent_turns, tool_calls, web_searches,
                        parent_session_id, synced_by_version
                 FROM counted_sessions WHERE harness = ?1 AND session_id = ?2",
                &key,
            )?);
            let Some(session) = session.get(0).cloned() else { return Ok(None) };
            json!({
                "session": session,
                "spans": rows(r.query_with(
                    "SELECT seq, kind, name, started_at, duration_ms, error, sidechain, parent_seq
                     FROM spans WHERE harness = ?1 AND session_id = ?2 ORDER BY seq LIMIT 2000",
                    &key,
                )?),
                "mcp": rows(r.query_with(
                    "SELECT server, calls, errors, last_call_at FROM mcp_calls WHERE harness = ?1 AND session_id = ?2 ORDER BY calls DESC",
                    &key,
                )?),
                "graph": graph(&r, &key)?,
            })
        }
        // One agent's context at every response, its compactions, and what
        // filled the context before each (RFC-110 D6): the main agent's
        // unless `agent` names a subagent. Points are arrays, [seq, at,
        // prompt, tool, mcp, other], since a long session has thousands.
        // `agents` lists every agent in the session with a timeline.
        "context" => {
            let session = [Value::Text(p.get("harness").to_string()), Value::Text(p.get("id").to_string())];
            let key = [session[0].clone(), session[1].clone(), Value::Text(p.get("agent").to_string())];
            let points = r.query_with(
                "SELECT seq, at, prompt, tool_tokens, mcp_tokens, other_tokens FROM context_points
                 WHERE harness = ?1 AND session_id = ?2 AND agent = ?3 ORDER BY seq",
                &key,
            )?;
            let points: Vec<Json> = points.rows.iter().map(|row| Json::Array(row.iter().map(crate::sql::value_json).collect())).collect();
            // The window is the session's model's; a subagent in the same
            // session may run another model, so it gets none.
            let (window, now) = if p.get("agent").is_empty() {
                let q =
                    r.query_with("SELECT context_window, context_now FROM sessions WHERE harness = ?1 AND session_id = ?2", &session)?;
                let col = |i: usize| q.rows.first().and_then(|row| row.get(i)).map(crate::sql::value_json).unwrap_or(Json::Null);
                (col(0), col(1))
            } else {
                (Json::Null, Json::Null)
            };
            json!({
                "agent": p.get("agent"),
                "window": window,
                // Only for a harness with no size per response (Kodelet).
                "now": now,
                "agents": rows(r.query_with(
                    "SELECT p.agent, a.agent_type, count(*) AS points, max(p.prompt) AS peak, min(p.at) AS started_at,
                            (SELECT count(*) FROM compactions c
                             WHERE c.harness = p.harness AND c.session_id = p.session_id AND c.agent = p.agent) AS compactions
                     FROM context_points p
                     LEFT JOIN subagents a ON a.harness = p.harness AND a.session_id = p.session_id AND a.agent_id = p.agent
                     WHERE p.harness = ?1 AND p.session_id = ?2
                     GROUP BY p.agent ORDER BY p.agent != '', started_at, p.agent",
                    &session,
                )?),
                "points": points,
                "compactions": rows(r.query_with(
                    "SELECT seq, at, triggered_by, detected_by, before_tokens, summary_tokens, after_tokens FROM compactions
                     WHERE harness = ?1 AND session_id = ?2 AND agent = ?3 ORDER BY seq",
                    &key,
                )?),
                "sources": rows(r.query_with(
                    "SELECT seq, origin, name, tokens FROM compaction_sources
                     WHERE harness = ?1 AND session_id = ?2 AND agent = ?3 ORDER BY seq, tokens DESC, name",
                    &key,
                )?),
            })
        }
        // One subagent's spans, for the waterfall under the run graph.
        "spans" => {
            let key =
                [Value::Text(p.get("harness").to_string()), Value::Text(p.get("id").to_string()), Value::Text(p.get("agent").to_string())];
            rows(r.query_with(
                "SELECT seq, kind, name, started_at, duration_ms, error, sidechain, parent_seq
                 FROM spans WHERE harness = ?1 AND session_id = ?2 AND agent = ?3 ORDER BY seq LIMIT 2000",
                &key,
            )?)
        }
        _ => return Ok(None),
    };
    Ok(Some(v))
}

/// One session's row for the footprint, with its own footprint.
struct FootprintRow {
    harness: String,
    session_id: String,
    model: Option<String>,
    project: Option<String>,
    last_activity: i64,
    tokens: u64,
    cost_usd: f64,
    f: Footprint,
}

/// The Footprint tab (RFC-112): the window's footprint and the one of the
/// same length before it, by day, model, project and harness, and the
/// heaviest sessions. Each session is estimated with its own model and
/// timings, then summed.
/// Every counted session from `from` on, for one harness or all, with its own
/// footprint.
fn footprint_rows(r: &Reader, f: &[Value; 3]) -> Result<Vec<FootprintRow>> {
    let q = r.query_with(
        &format!(
            "SELECT s.harness, s.session_id, s.model, s.project, s.last_activity,
                    s.input, s.cache_write_5m, s.cache_write_1h, s.cache_write_unsplit, s.cache_read, s.output,
                    s.cost_usd, s.unpriced_tokens, coalesce(t.responses_timed, 0), coalesce(t.inference_ms, 0)
             FROM counted_sessions s
             LEFT JOIN ({}) t ON t.harness = s.harness AND t.session_id = s.session_id
             WHERE {FILTER_S}",
            agent_top_store::TIMING_SQL
        ),
        f,
    )?;
    let table = agent_top_core::energy::table();
    let mut out = Vec::with_capacity(q.rows.len());
    for row in &q.rows {
        let text = |i: usize| match row.get(i) {
            Some(Value::Text(t)) => Some(t.clone()),
            _ => None,
        };
        let n = |i: usize| match row.get(i) {
            Some(Value::Integer(v)) => (*v).max(0) as u64,
            Some(Value::Real(v)) => v.max(0.0) as u64,
            _ => 0,
        };
        let real = |i: usize| match row.get(i) {
            Some(Value::Real(v)) => *v,
            Some(Value::Integer(v)) => *v as f64,
            _ => 0.0,
        };
        let usage = TokenUsage {
            input: n(5),
            cache_write_5m: n(6),
            cache_write_1h: n(7),
            cache_write_unsplit: n(8),
            cache_read: n(9),
            output: n(10),
        };
        let model = text(2);
        let f = Footprint::session(
            &Activity {
                model: model.as_deref(),
                usage,
                cost_usd: real(11),
                unpriced_tokens: n(12),
                responses_timed: n(13),
                inference_ms: n(14),
            },
            table,
        );
        out.push(FootprintRow {
            harness: text(0).unwrap_or_default(),
            session_id: text(1).unwrap_or_default(),
            model,
            project: text(3),
            last_activity: n(4) as i64,
            tokens: usage.total(),
            cost_usd: real(11),
            f,
        });
    }
    Ok(out)
}

/// `YYYY-MM-DD` of a time in milliseconds, UTC.
fn day_of(ms: i64) -> String {
    let (y, m, d) = crate::report::civil_from_days(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

/// The Footprint tab (RFC-112): the window's footprint and the one of the
/// same length before it, by day, model, project and harness, and the
/// heaviest sessions. Each session is estimated with its own model and
/// timings, then summed.
fn footprint_api(r: &Reader, p: &Params) -> Result<Json> {
    let since: i64 = p.get("since").parse().unwrap_or(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let prev_since = (since > 0 && now > since).then(|| (since - (now - since)).max(0));
    let table = agent_top_core::energy::table();
    let (mut now_rows, mut before) = (Vec::new(), Footprint::default());
    let (mut before_sessions, mut before_cost, mut before_tokens) = (0u64, 0.0f64, 0u64);
    for row in footprint_rows(r, &p.filter_from(prev_since.unwrap_or(since)))? {
        if row.last_activity >= since {
            now_rows.push(row);
        } else {
            before.add(&row.f);
            before_sessions += 1;
            before_cost += row.cost_usd;
            before_tokens += row.tokens;
        }
    }

    // A timed session's footprint is spread over the days its responses ran,
    // in proportion to their duration; an untimed one lands on its last day.
    let days = r.query_with(
        "SELECT harness, session_id, date(started_at / 1000, 'unixepoch') AS day, sum(min(duration_ms, 600000))
         FROM (SELECT harness, session_id, started_at, duration_ms FROM spans WHERE kind = 'inference' AND duration_ms IS NOT NULL
               UNION ALL
               SELECT harness, session_id, started_at, duration_ms FROM telemetry_spans WHERE usage_role = 'inference' AND open = 0)
         WHERE (?2 = '' OR harness = ?2) AND started_at >= ?1 - 86400000 * 400
         GROUP BY 1, 2, 3",
        &[Value::Integer(since), Value::Text(p.get("harness").to_string())],
    )?;
    let mut by_session_day: HashMap<(String, String), Vec<(String, u64)>> = HashMap::new();
    for row in &days.rows {
        if let (Some(Value::Text(h)), Some(Value::Text(id)), Some(Value::Text(day)), Some(Value::Integer(ms))) =
            (row.first(), row.get(1), row.get(2), row.get(3))
        {
            by_session_day.entry((h.clone(), id.clone())).or_default().push((day.clone(), (*ms).max(0) as u64));
        }
    }

    let mut total = Footprint::default();
    let mut groups: [HashMap<String, (Footprint, f64)>; 4] = Default::default();
    for s in &now_rows {
        total.add(&s.f);
        let keys =
            [s.model.clone().unwrap_or_else(|| "unknown".into()), s.project.clone().unwrap_or_else(|| "unknown".into()), s.harness.clone()];
        for (g, k) in groups[1..].iter_mut().zip(keys) {
            let e = g.entry(k).or_default();
            e.0.add(&s.f);
            e.1 += s.cost_usd;
        }
        let spread = by_session_day.get(&(s.harness.clone(), s.session_id.clone())).filter(|_| s.f.method() == footprint::Method::Time);
        let parts: Vec<(String, f64)> = match spread {
            Some(days) => {
                let all = days.iter().map(|(_, ms)| *ms).sum::<u64>().max(1) as f64;
                days.iter().map(|(d, ms)| (d.clone(), *ms as f64 / all)).collect()
            }
            None => vec![(day_of(s.last_activity), 1.0)],
        };
        let since_day = day_of(since);
        for (day, share) in parts {
            // A session that started before the window keeps only its days in it.
            if since > 0 && day < since_day {
                continue;
            }
            let e = groups[0].entry(day).or_default();
            e.0.add(&s.f.share(share));
            e.1 += s.cost_usd * share;
        }
    }
    let list = |g: &HashMap<String, (Footprint, f64)>, by_name: bool| -> Json {
        let mut v: Vec<(&String, &(Footprint, f64))> = g.iter().collect();
        if by_name {
            v.sort_by(|a, b| a.0.cmp(b.0));
        } else {
            v.sort_by(|a, b| b.1.0.co2e_g.p50.partial_cmp(&a.1.0.co2e_g.p50).unwrap_or(std::cmp::Ordering::Equal));
        }
        Json::Array(
            v.into_iter()
                .map(|(k, (f, cost))| {
                    let mut j = f.to_json();
                    j["name"] = json!(k);
                    j["cost_usd"] = json!(cost);
                    j
                })
                .collect(),
        )
    };
    let by_context = footprint_by_context(r, &p.filter(), &now_rows)?;
    let (cost, tokens) = (now_rows.iter().map(|s| s.cost_usd).sum::<f64>(), now_rows.iter().map(|s| s.tokens).sum::<u64>());
    now_rows.sort_by(|a, b| b.f.co2e_g.p50.partial_cmp(&a.f.co2e_g.p50).unwrap_or(std::cmp::Ordering::Equal));
    let top: Vec<Json> = now_rows
        .iter()
        .take(10)
        .map(|s| {
            json!({
                "harness": s.harness, "session_id": s.session_id, "model": s.model, "project": s.project,
                "last_activity": s.last_activity, "tokens": s.tokens, "cost_usd": s.cost_usd,
                "method": s.f.method().key(), "host": footprint::host_of(s.model.as_deref()).name,
                "footprint": s.f.to_json(),
            })
        })
        .collect();
    Ok(json!({
        "since": since,
        "previous_since": prev_since,
        "sessions": now_rows.len(),
        "total": total.to_json(),
        "cost_usd": cost,
        "tokens": tokens,
        "previous": prev_since.map(|_| json!({
            "sessions": before_sessions, "footprint": before.to_json(), "cost_usd": before_cost, "tokens": before_tokens,
        })),
        "by_context": by_context,
        "by_day": list(&groups[0], true),
        "by_model": list(&groups[1], false),
        "by_project": list(&groups[2], false),
        "by_harness": list(&groups[3], false),
        "top_sessions": top,
        "assumptions": footprint::assumptions(),
        "table": energy_meta(table),
    }))
}

/// The response-time footprint by the context each response carried
/// (RFC-113). Each timed response is paired with its context point, and the
/// session's footprint is shared out by the responses' capped durations.
/// Time the pairing cannot place, and sessions estimated another way, are
/// totalled apart.
fn footprint_by_context(r: &Reader, f: &[Value; 3], rows: &[FootprintRow]) -> Result<Json> {
    use crate::insights::{BUCKET_LABELS, bucket_of, pair};
    type Key = (String, String, String);
    let read = |sql: &str| -> Result<HashMap<Key, Vec<(i64, i64)>>> {
        let q = r.query_with(&format!("{sql} WHERE {FILTER_S} AND x.t IS NOT NULL ORDER BY 1, 2, 3, 4"), f)?;
        let mut m: HashMap<Key, Vec<(i64, i64)>> = HashMap::new();
        for row in &q.rows {
            let t = |i: usize| match row.get(i) {
                Some(Value::Text(t)) => t.clone(),
                _ => String::new(),
            };
            let n = |i: usize| match row.get(i) {
                Some(Value::Integer(v)) => *v,
                _ => 0,
            };
            m.entry((t(0), t(1), t(2))).or_default().push((n(3), n(4)));
        }
        Ok(m)
    };
    let spans = read(
        "SELECT x.harness, x.session_id, coalesce(x.agent, ''), x.t, x.duration_ms
         FROM (SELECT harness, session_id, agent, started_at AS t, duration_ms FROM spans
               WHERE kind = 'inference' AND duration_ms IS NOT NULL) x
         JOIN counted_sessions s ON s.harness = x.harness AND s.session_id = x.session_id",
    )?;
    let points = read(
        "SELECT x.harness, x.session_id, x.agent, x.t, x.prompt
         FROM (SELECT harness, session_id, agent, at AS t, prompt FROM context_points) x
         JOIN counted_sessions s ON s.harness = x.harness AND s.session_id = x.session_id",
    )?;
    let mut paired: HashMap<(String, String), Vec<(u64, i64)>> = HashMap::new();
    for (k, s) in &spans {
        if let Some(p) = points.get(k) {
            let p: Vec<(i64, u64)> = p.iter().map(|&(at, prompt)| (at, prompt.max(0) as u64)).collect();
            paired.entry((k.0.clone(), k.1.clone())).or_default().extend(pair(s, &p));
        }
    }
    let mut buckets = vec![(Footprint::default(), 0u64); BUCKET_LABELS.len()];
    let (mut unpaired, mut other) = (Footprint::default(), Footprint::default());
    for s in rows {
        if s.f.method() != footprint::Method::Time || s.f.inference_ms == 0 {
            other.add(&s.f);
            continue;
        }
        let all = s.f.inference_ms as f64;
        let mut placed = 0.0;
        for &(prompt, ms) in paired.get(&(s.harness.clone(), s.session_id.clone())).map(Vec::as_slice).unwrap_or(&[]) {
            let k = (ms.clamp(0, footprint::MAX_RESPONSE_MS as i64) as f64 / all).min(1.0 - placed);
            placed += k;
            let b = &mut buckets[bucket_of(prompt)];
            b.0.add(&s.f.share(k));
            b.1 += 1;
        }
        if placed < 1.0 {
            unpaired.add(&s.f.share(1.0 - placed));
        }
    }
    Ok(json!({
        "buckets": buckets.iter().zip(BUCKET_LABELS).map(|((f, n), l)| json!({
            "bucket": l, "responses": n, "co2e_g": f.co2e_g.to_json(), "energy_wh": f.energy_wh.to_json(),
        })).collect::<Vec<_>>(),
        "unpaired": { "co2e_g": unpaired.co2e_g.to_json(), "energy_wh": unpaired.energy_wh.to_json() },
        "other_methods": { "co2e_g": other.co2e_g.to_json(), "energy_wh": other.energy_wh.to_json(), "sessions": other.sessions },
    }))
}

/// What the page needs to know about the energy table: whether there is one
/// to estimate with, where it is, and the grid figure and its source. The
/// models' own sources are in `agent-top report --energy --json`.
fn energy_meta(t: &agent_top_core::energy::Table) -> Json {
    json!({
        "usable": t.is_usable(),
        "path": t.path.as_deref().map(|p| p.to_string_lossy().into_owned()),
        "warnings": t.warnings,
        "grid": t.gco2e_per_kwh.map(Range::to_json),
        "grid_source": t.grid_source,
        "models": t.entries.iter().map(|e| e.model.clone()).collect::<Vec<_>>(),
    })
}

/// A session as a trunk and its branches: the main agent's turns, each
/// subagent with the call that spawned it, and the tools each of them used.
///
/// A subagent is whatever the spans name in `agent`; its type, tokens and
/// spawning call come from the `subagents` row when the harness wrote one.
/// The spawning call is joined by its id, never by time, so a run the harness
/// did not link has no `spawn_seq` and the page draws it unattached. A forked
/// subagent starts from its parent's conversation, and its transcript repeats
/// the call that forked it under its own `agent`; that copy is not the spawn.
fn graph(r: &Reader, key: &[Value; 2]) -> Result<Json> {
    Ok(json!({
        "turns": rows(r.query_with(
            "WITH c AS (
                 SELECT parent_seq, sum(kind = 'tool') AS tools, sum(kind = 'tool' AND error) AS errors
                 FROM spans WHERE harness = ?1 AND session_id = ?2 AND sidechain = 0 GROUP BY parent_seq
             )
             SELECT t.seq, t.started_at, t.duration_ms, coalesce(c.tools, 0) AS tools, coalesce(c.errors, 0) AS errors
             FROM spans t LEFT JOIN c ON c.parent_seq = t.seq
             WHERE t.harness = ?1 AND t.session_id = ?2 AND t.kind = 'turn' AND t.sidechain = 0 ORDER BY t.seq",
            key,
        )?),
        "agents": rows(r.query_with(
            "WITH a AS (
                 SELECT agent, min(started_at) AS started_at, max(started_at + coalesce(duration_ms, 0)) AS ended_at,
                        sum(kind = 'tool') AS calls, sum(kind = 'tool' AND error) AS errors,
                        sum(kind = 'tool' AND duration_ms IS NULL) AS open_calls
                 FROM spans WHERE harness = ?1 AND session_id = ?2 AND agent IS NOT NULL GROUP BY agent
             )
             SELECT a.agent AS agent_id, m.agent_type, m.model, m.tokens, m.cost_usd, m.unpriced_tokens,
                    a.started_at, a.ended_at, a.calls, a.errors, a.open_calls,
                    p.seq AS spawn_seq, p.started_at AS spawn_started_at, p.duration_ms AS spawn_duration_ms,
                    p.parent_seq AS spawn_turn_seq, p.agent AS spawn_agent, p.name AS spawn_name, p.error AS spawn_error
             FROM a
             LEFT JOIN subagents m ON m.harness = ?1 AND m.session_id = ?2 AND m.agent_id = a.agent
             LEFT JOIN spans p ON p.harness = ?1 AND p.session_id = ?2 AND p.seq = (
                 SELECT min(q.seq) FROM spans q
                 WHERE q.harness = ?1 AND q.session_id = ?2 AND q.kind = 'tool' AND q.span_id = m.spawned_by
                   AND q.agent IS NOT a.agent
             )
             ORDER BY a.started_at, a.agent",
            key,
        )?),
        "tools": rows(r.query_with(
            "SELECT agent, name, count(*) AS calls, sum(error) AS errors
             FROM spans WHERE harness = ?1 AND session_id = ?2 AND kind = 'tool' AND agent IS NOT NULL
             GROUP BY agent, name ORDER BY agent, calls DESC, name",
            key,
        )?),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_server_s_names_are_accepted_as_host() {
        let a = "127.0.0.1:4320";
        assert!(host_allowed(Some("127.0.0.1:4320"), a, 4320));
        assert!(host_allowed(Some("localhost:4320"), a, 4320));
        assert!(host_allowed(Some("[::1]:4320"), a, 4320));
        assert!(!host_allowed(Some("evil.example:4320"), a, 4320));
        assert!(!host_allowed(Some("localhost:9999"), a, 4320));
        assert!(!host_allowed(None, a, 4320));
    }

    #[test]
    fn query_strings_are_decoded() {
        let p = Params::parse("harness=open%20code&id=a%2Fb&since=5&x=%zz+y");
        assert_eq!((p.get("harness"), p.get("id"), p.get("since"), p.get("x")), ("open code", "a/b", "5", "%zz y"));
    }
}
