//! `agent-top ui` end to end, against the real binary and a store synced from
//! a golden fixture: the page and its API answer, the numbers match `sql`,
//! and requests that should not be served are refused.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Ui {
    child: Child,
    port: u16,
    dir: PathBuf,
}

impl Drop for Ui {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_agent-top")
}

/// A store holding one Claude fixture session, and `ui` serving it.
fn start(tag: &str) -> Ui {
    start_with(tag, |_| {})
}

/// `start`, after `more` has added transcripts to the Claude project directory.
fn start_with(tag: &str, more: impl FnOnce(&Path)) -> Ui {
    let dir = std::env::temp_dir().join(format!("agent-top-ui-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let home = dir.join("home");
    let projects = home.join(".claude/projects/-Users-dev-code-example");
    std::fs::create_dir_all(&projects).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../agent-top-core/tests/fixtures/claude-2.1.278.jsonl");
    std::fs::copy(&fixture, projects.join("00000000-1111-2222-3333-555555555555.jsonl")).unwrap();
    more(&projects);
    let db = dir.join("agent-top.db");
    let run = |args: &[&str]| {
        let mut c = Command::new(bin());
        c.args(args)
            .arg("--db")
            .arg(&db)
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &home)
            .env("AGENT_TOP_NO_UPDATE_CHECK", "1")
            // The energy table comes from this home only, never the developer's.
            .env_remove("AGENT_TOP_ENERGY")
            .env_remove("XDG_CONFIG_HOME")
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    };
    assert!(run(&["sync"]).status().unwrap().success());
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let child = run(&["ui", "--addr", &format!("127.0.0.1:{port}")]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(Instant::now() < deadline, "ui did not start listening");
        std::thread::sleep(Duration::from_millis(50));
    }
    Ui { child, port, dir }
}

/// Status, headers and body of one request.
fn request(port: u16, method: &str, path: &str, host: &str) -> (u16, String, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(s, "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    // A font is binary; only its status and headers matter here.
    let resp = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = resp.split_once("\r\n\r\n").unwrap_or((&resp, ""));
    let status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (status, head.to_ascii_lowercase(), body.to_string())
}

fn get_json(ui: &Ui, path: &str) -> serde_json::Value {
    let (status, _, body) = request(ui.port, "GET", path, &format!("127.0.0.1:{}", ui.port));
    assert_eq!(status, 200, "{path}: {body}");
    serde_json::from_str(&body).unwrap()
}

#[test]
fn the_page_and_its_api_answer_with_the_store_s_numbers() {
    let ui = start("api");
    let host = format!("127.0.0.1:{}", ui.port);
    let (status, head, body) = request(ui.port, "GET", "/", &host);
    assert_eq!(status, 200);
    assert!(body.contains("<script src=\"/app.js\""));
    assert!(head.contains("content-security-policy: default-src 'self'"), "{head}");
    assert!(head.contains("x-frame-options: deny"));
    for asset in ["/app.js", "/app.css", "/favicon.svg", "/fonts/Geist.woff2", "/fonts/JetBrainsMono.woff2"] {
        let (status, head, _) = request(ui.port, "GET", asset, &host);
        assert_eq!(status, 200, "{asset}");
        if asset.ends_with(".woff2") {
            assert!(head.contains("content-type: font/woff2"), "{head}");
        }
    }

    let ov = get_json(&ui, "/api/overview?since=0");
    let totals = &ov["totals"];
    assert_eq!(totals["sessions"], 1);
    assert!(totals["cost_usd"].as_f64().unwrap() > 0.0);
    let out = Command::new(bin())
        .args(["sql", "--json", "--db"])
        .arg(ui.dir.join("agent-top.db"))
        .arg("SELECT tokens, cost_usd FROM counted_sessions")
        .output()
        .unwrap();
    let direct: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(totals["tokens"], direct[0]["tokens"]);
    assert_eq!(totals["cost_usd"], direct[0]["cost_usd"]);
    assert_eq!(ov["by_day"].as_array().unwrap().len(), 1);

    let sessions = get_json(&ui, "/api/sessions?since=0&harness=claude");
    let id = sessions[0]["session_id"].as_str().unwrap().to_string();
    let detail = get_json(&ui, &format!("/api/session?harness=claude&id={id}"));
    assert_eq!(detail["session"]["session_id"], id.as_str());
    assert!(!detail["spans"].as_array().unwrap().is_empty());
    assert!(get_json(&ui, "/api/tools?since=0").as_array().is_some());
    assert_eq!(get_json(&ui, "/api/sessions?since=0&harness=codex").as_array().unwrap().len(), 0);
    assert_eq!(get_json(&ui, "/api/meta")["counts"]["sessions"], 1);

    // The Report tab: each grouping adds up to the overview's totals, and its
    // token columns add up to the session's tokens.
    for by in ["harness", "model", "project", "day"] {
        let groups = get_json(&ui, &format!("/api/report?since=0&by={by}"));
        let groups = groups.as_array().unwrap();
        assert_eq!(groups.len(), 1, "{by}");
        let g = &groups[0];
        assert_eq!(g["tokens"], totals["tokens"], "{by}");
        assert_eq!(g["cost_usd"], totals["cost_usd"], "{by}");
        let parts: i64 = ["input", "cache_write", "cache_read", "output"].iter().map(|k| g[*k].as_i64().unwrap()).sum();
        assert_eq!(parts, g["tokens"].as_i64().unwrap(), "{by}");
    }
    assert_eq!(get_json(&ui, "/api/report?since=0&by=harness")[0]["name"], "claude");
    // Anything else groups by harness; the value never reaches the SQL.
    assert_eq!(get_json(&ui, "/api/report?since=0&by=1;DROP")[0]["name"], "claude");
    // No energy table in this home: no estimate anywhere.
    assert_eq!(get_json(&ui, "/api/meta")["energy"]["usable"], false);
    assert!(get_json(&ui, "/api/report?since=0&by=model")[0].get("estimate").is_none());
    // The footprint still has the built-in methods: every token is estimated
    // by response time or list price, and the total matches the groups.
    let fp = get_json(&ui, "/api/footprint?since=0");
    let t = &fp["total"];
    let m = &t["tokens_by_method"];
    assert_eq!(m["table"], 0, "{fp}");
    assert_eq!(
        m["time"].as_i64().unwrap() + m["price"].as_i64().unwrap() + m["none"].as_i64().unwrap(),
        totals["tokens"].as_i64().unwrap()
    );
    assert!(t["co2e_g"]["p5"].as_f64().unwrap() <= t["co2e_g"]["p50"].as_f64().unwrap());
    assert!(t["co2e_g"]["p50"].as_f64().unwrap() <= t["co2e_g"]["p95"].as_f64().unwrap());
    let by_model: f64 = fp["by_model"].as_array().unwrap().iter().map(|r| r["co2e_g"]["p50"].as_f64().unwrap()).sum();
    assert!((by_model - t["co2e_g"]["p50"].as_f64().unwrap()).abs() < 1e-6, "{fp}");
    assert!(fp["previous"].is_null(), "no window before \"all\"");
    assert!(fp["assumptions"]["request_power_kw"]["p50"].is_number());
}

#[test]
fn with_an_energy_table_its_models_are_estimated_from_it() {
    let ui = start_with("energy", |projects| {
        // home/.claude/projects/<dir> -> home/.config/agent-top/energy.toml
        let home = projects.parent().unwrap().parent().unwrap().parent().unwrap();
        let dir = home.join(".config/agent-top");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("energy.toml"),
            "[grid]\ngco2e_per_kwh = [100, 400]\nsource = \"t\"\nchecked = \"2026-11-28\"\n\n\
             [models.\"claude-opus-5\"]\ninput = 1\ncache_write = 1\ncache_read = 1\noutput = 1\n\
             source = \"t\"\nchecked = \"2026-11-28\"\n",
        )
        .unwrap();
    });
    let meta = get_json(&ui, "/api/meta");
    assert_eq!(meta["energy"]["usable"], true, "{meta}");
    let groups = get_json(&ui, "/api/report?since=0&by=model");
    let g = &groups[0];
    let f = &g["footprint"];
    assert_eq!(f["estimated"], true);
    assert_eq!(g["name"], "claude-opus-5", "the fixture's model");
    // The table lists the model, so it wins over the built-in methods.
    assert_eq!(f["tokens_by_method"]["table"], g["tokens"], "{g}");
    {
        // 1 Wh per million tokens of every kind: the energy is the token count in millions.
        let wh = g["tokens"].as_f64().unwrap() / 1e6;
        assert!((f["energy_wh"]["p5"].as_f64().unwrap() - wh).abs() < 1e-9, "{g}");
        assert!((f["co2e_g"]["p95"].as_f64().unwrap() - wh / 1000.0 * 400.0).abs() < 1e-9, "{g}");
    }
    let fp = get_json(&ui, "/api/footprint?since=0");
    assert_eq!(fp["total"]["tokens_by_method"]["table"], g["tokens"], "{fp}");
}

#[test]
fn a_session_with_a_subagent_is_served_as_a_trunk_and_a_branch() {
    let ui = start_with("graph", |projects| {
        std::fs::write(
            projects.join("abc.jsonl"),
            concat!(
                r#"{"type":"user","timestamp":"2026-09-03T07:00:00.000Z","sessionId":"abc","message":{"role":"user","content":[{"type":"text","text":"go"}]}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","sessionId":"abc","message":{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_agent","name":"Agent"}],"usage":{"input_tokens":100,"output_tokens":10}}}"#,
                "\n",
                r#"{"type":"user","timestamp":"2026-09-03T07:00:09.000Z","sessionId":"abc","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_agent"}]}}"#,
                "\n",
            ),
        )
        .unwrap();
        let subs = projects.join("abc/subagents");
        std::fs::create_dir_all(&subs).unwrap();
        std::fs::write(subs.join("agent-a1.meta.json"), r#"{"agentType":"Explore","toolUseId":"toolu_agent","description":"not kept"}"#)
            .unwrap();
        std::fs::write(
            subs.join("agent-a1.jsonl"),
            concat!(
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:02.000Z","sessionId":"abc","isSidechain":true,"agentId":"a1","message":{"id":"s1","model":"claude-opus-5","stop_reason":"tool_use","content":[{"type":"tool_use","id":"toolu_sub","name":"Grep"}],"usage":{"input_tokens":1000,"output_tokens":100}}}"#,
                "\n",
                r#"{"type":"user","timestamp":"2026-09-03T07:00:04.000Z","sessionId":"abc","isSidechain":true,"agentId":"a1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_sub","is_error":true}]}}"#,
                "\n",
            ),
        )
        .unwrap();
    });
    let detail = get_json(&ui, "/api/session?harness=claude&id=abc");
    let graph = &detail["graph"];
    assert_eq!(graph["turns"].as_array().unwrap().len(), 1, "the main agent's one turn; the subagent has none of its own");
    assert_eq!(graph["turns"][0]["tools"], 1);
    let agents = graph["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 1);
    let a = &agents[0];
    assert_eq!((a["agent_id"].as_str(), a["agent_type"].as_str(), a["spawn_name"].as_str()), (Some("a1"), Some("Explore"), Some("Agent")));
    assert_eq!((a["calls"].as_i64(), a["errors"].as_i64(), a["tokens"].as_i64()), (Some(1), Some(1), Some(1100)));
    // The branch hangs off the call that spawned it, in the turn that call ran in.
    assert_eq!(a["spawn_turn_seq"], graph["turns"][0]["seq"]);
    assert_eq!(a["spawn_duration_ms"], 8_000);
    assert_eq!(graph["tools"][0]["name"], "Grep");

    let spans = get_json(&ui, "/api/spans?harness=claude&id=abc&agent=a1");
    let names: Vec<&str> = spans.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Grep", "inference"], "its call, and the inference its result started");
    assert_eq!(get_json(&ui, "/api/spans?harness=claude&id=abc&agent=nobody").as_array().unwrap().len(), 0);

    // A session without subagents has a trunk and nothing on it.
    let plain = get_json(&ui, "/api/session?harness=claude&id=00000000-1111-2222-3333-555555555555");
    assert!(plain["graph"]["agents"].as_array().unwrap().is_empty());
    assert!(!plain["graph"]["turns"].as_array().unwrap().is_empty());
}

#[test]
fn a_session_s_context_timeline_is_served_with_its_compactions() {
    let ui = start_with("context", |projects| {
        std::fs::write(
            projects.join("ctx.jsonl"),
            concat!(
                r#"{"type":"user","timestamp":"2026-09-03T07:00:00.000Z","sessionId":"ctx","message":{"role":"user","content":"go"}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","sessionId":"ctx","message":{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t1","name":"Read"}],"usage":{"input_tokens":10000,"output_tokens":10}}}"#,
                "\n",
                r#"{"type":"user","timestamp":"2026-09-03T07:00:02.000Z","sessionId":"ctx","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1"}]}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:03.000Z","sessionId":"ctx","message":{"id":"m2","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{"type":"text"}],"usage":{"input_tokens":50000,"output_tokens":10}}}"#,
                "\n",
                r#"{"type":"system","subtype":"compact_boundary","timestamp":"2026-09-03T07:01:00.000Z","compactMetadata":{"trigger":"manual","preTokens":52000,"postTokens":3000}}"#,
                "\n",
                r#"{"type":"user","timestamp":"2026-09-03T07:01:01.000Z","sessionId":"ctx","isCompactSummary":true,"message":{"role":"user","content":"a summary"}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-09-03T07:01:05.000Z","sessionId":"ctx","message":{"id":"m3","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{"type":"text"}],"usage":{"input_tokens":12000,"output_tokens":10}}}"#,
                "\n",
            ),
        )
        .unwrap();
        // A subagent with a timeline of its own.
        let sub = projects.join("ctx").join("subagents");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("agent-a1.meta.json"), r#"{"agentType":"Explore"}"#).unwrap();
        std::fs::write(
            sub.join("agent-a1.jsonl"),
            concat!(
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:04.000Z","sessionId":"ctx","isSidechain":true,"agentId":"a1","message":{"id":"s1","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{"input_tokens":4000,"output_tokens":5}}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-09-03T07:00:05.000Z","sessionId":"ctx","isSidechain":true,"agentId":"a1","message":{"id":"s2","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{"input_tokens":6000,"output_tokens":5}}}"#,
                "\n",
            ),
        )
        .unwrap();
    });
    let c = get_json(&ui, "/api/context?harness=claude&id=ctx");
    let agents: Vec<(&str, Option<&str>, i64)> = c["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["agent"].as_str().unwrap(), a["agent_type"].as_str(), a["points"].as_i64().unwrap()))
        .collect();
    assert_eq!(agents, [("", None, 3), ("a1", Some("Explore"), 2)], "the main agent first");
    let sub = get_json(&ui, "/api/context?harness=claude&id=ctx&agent=a1");
    let prompts: Vec<i64> = sub["points"].as_array().unwrap().iter().map(|p| p[2].as_i64().unwrap()).collect();
    assert_eq!(prompts, [4_000, 6_000]);
    assert!(sub["compactions"].as_array().unwrap().is_empty());
    let prompts: Vec<i64> = c["points"].as_array().unwrap().iter().map(|p| p[2].as_i64().unwrap()).collect();
    assert_eq!(prompts, [10_000, 50_000, 12_000]);
    let k = &c["compactions"][0];
    assert_eq!((k["seq"].as_i64(), k["triggered_by"].as_str(), k["detected_by"].as_str()), (Some(2), Some("manual"), Some("harness")));
    assert_eq!(
        (k["before_tokens"].as_i64(), k["summary_tokens"].as_i64(), k["after_tokens"].as_i64()),
        (Some(52_000), Some(3_000), Some(12_000))
    );
    assert!(c["sources"].as_array().unwrap().iter().any(|s| s["name"] == "Read" && s["seq"] == 2));
    let ov = get_json(&ui, "/api/overview?since=0");
    assert_eq!((ov["compactions"]["compactions"].as_i64(), ov["compactions"]["sessions"].as_i64()), (Some(1), Some(1)));
    // A session that never compacted still has its line, and no rules.
    let plain = get_json(&ui, "/api/context?harness=claude&id=00000000-1111-2222-3333-555555555555");
    assert!(plain["points"].as_array().unwrap().len() > 1);
    assert!(plain["compactions"].as_array().unwrap().is_empty());

    // Insights, Context view: the two sessions together.
    let all = get_json(&ui, "/api/contexts?since=0");
    assert_eq!((all["sessions"].as_i64(), all["with_timeline"].as_i64()), (Some(2), Some(2)));
    let peaks: i64 = all["peaks"].as_array().unwrap().iter().map(|p| p["sessions"].as_i64().unwrap()).sum();
    assert_eq!(peaks, 2, "each session in one bucket");
    let k = &all["compactions"];
    assert_eq!((k["total"].as_i64(), k["manual"].as_i64(), k["sessions"].as_i64()), (Some(1), Some(1), Some(1)));
    assert_eq!((k["before_tokens"].as_i64(), k["after_tokens"].as_i64()), (Some(52_000), Some(12_000)));
    let s = &all["agents"]["subagents"];
    assert_eq!((s["agents"].as_i64(), s["responses"].as_i64(), s["reread"].as_i64()), (Some(1), Some(2), Some(10_000)));
    assert!(all["sources"].as_array().unwrap().iter().any(|s| s["name"] == "Read"));
    let ctx = all["top_sessions"].as_array().unwrap().iter().find(|s| s["session_id"] == "ctx").unwrap();
    assert_eq!(
        (ctx["responses"].as_i64(), ctx["reread"].as_i64(), ctx["peak"].as_i64(), ctx["compactions"].as_i64()),
        (Some(5), Some(82_000), Some(50_000), Some(1)),
        "{ctx}"
    );
    let t = &all["totals"];
    assert_eq!(t["tool"].as_i64().unwrap() + t["mcp"].as_i64().unwrap() + t["other"].as_i64().unwrap(), t["reread"].as_i64().unwrap());
    // The project filter reaches every view.
    let none = get_json(&ui, "/api/contexts?since=0&project=no-such-project");
    assert_eq!(none["sessions"], 0);
    assert_eq!(get_json(&ui, "/api/overview?since=0&project=no-such-project")["totals"]["sessions"], 0);
    assert_eq!(get_json(&ui, "/api/footprint?since=0&project=no-such-project")["sessions"], 0);
    let projects = get_json(&ui, "/api/meta")["projects"].clone();
    let first = projects[0]["project"].as_str().unwrap().to_string();
    let one = get_json(&ui, &format!("/api/overview?since=0&project={first}"));
    assert_eq!(one["totals"]["sessions"], projects[0]["sessions"]);
}

#[test]
fn requests_it_should_not_serve_are_refused() {
    let ui = start("refused");
    let host = format!("127.0.0.1:{}", ui.port);
    assert_eq!(request(ui.port, "GET", "/api/meta", "evil.example").0, 403);
    assert_eq!(request(ui.port, "GET", "/api/meta", &format!("attacker.test:{}", ui.port)).0, 403);
    assert_eq!(request(ui.port, "POST", "/api/meta", &host).0, 405);
    assert_eq!(request(ui.port, "GET", "/api/nope", &host).0, 404);
    assert_eq!(request(ui.port, "GET", "/api/session?harness=claude&id=missing", &host).0, 404);
    assert_eq!(request(ui.port, "GET", "/../Cargo.toml", &host).0, 404);
    assert_eq!(request(ui.port, "GET", "/", &format!("localhost:{}", ui.port)).0, 200);
}

/// Insights, Prompts view: counts and sizes from the store's prompts table,
/// with days and hours in the time zone the page asks for.
#[test]
fn the_prompts_view_counts_what_the_person_sent() {
    let ui = start_with("prompts", |projects| {
        let line = |at: &str, content: &str| {
            format!(
                r#"{{"type":"user","timestamp":"2026-12-21T23:{at}:00.000Z","sessionId":"pr","cwd":"/Users/dev/code/shop","message":{{"role":"user","content":{content}}}}}"#
            )
        };
        let reply = r#"{"type":"assistant","timestamp":"2026-12-21T23:59:00.000Z","message":{"id":"m1","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{"input_tokens":5,"output_tokens":5}}}"#;
        let text = [
            line("30", r#""add a test for the cart""#),
            line("31", r#""<command-name>/compact</command-name>""#),
            line("32", r#""<task-notification>done</task-notification>""#),
            reply.to_string(),
        ]
        .join("\n");
        std::fs::write(projects.join("pr.jsonl"), text + "\n").unwrap();
    });
    let utc = get_json(&ui, "/api/prompts?since=0&tz=0");
    let t = &utc["totals"];
    assert_eq!((t["prompts"].as_i64(), t["commands"].as_i64(), t["max"].as_i64()), (Some(1), Some(1), Some(23)), "{t}");
    let shop = utc["by_project"].as_array().unwrap().iter().find(|p| p["project"] == "shop").unwrap();
    assert_eq!(shop["prompts"], 1);
    assert_eq!(utc["by_day"][0]["day"], "2026-12-21");
    // 2026-12-21 is a Monday: both lines at 23:00 UTC, Tuesday 00:00 an hour east.
    assert_eq!(utc["heatmap"][0][23], 2);
    let east = get_json(&ui, "/api/prompts?since=0&tz=60");
    assert_eq!(east["heatmap"][1][0], 2);
    assert_eq!(east["tz"], 60);
    assert!(utc["coverage"].as_array().unwrap().iter().any(|c| c["harness"] == "claude" && c["with_prompts"].as_i64() > Some(0)));
}
