//! Claude Code: `~/.claude/sessions/<pid>.json` registry and
//! `~/.claude/projects/<encoded-cwd>/<session>.jsonl` transcripts.
//!
//! Format notes (verified on Claude Code 2.1.259, 2026-09-03):
//! * One API response is written as several lines, one per content block,
//!   every line carrying the same `message.id` and the same `message.usage`.
//!   Usage must be counted once per id.
//! * `usage.cache_creation.ephemeral_1h_input_tokens` /
//!   `ephemeral_5m_input_tokens` split cache writes by TTL, which have
//!   different prices.
//! * Subagents (Claude Code 2.1.233 and later): each Agent-tool call gets its
//!   own transcript at `<project>/<session>/subagents/agent-<id>.jsonl`, every
//!   line carrying the parent's `sessionId`, `isSidechain: true` and an
//!   `agentId`, with `agent-<id>.meta.json` beside it naming the agent type
//!   and the spawning `toolUseId`. The parent transcript no longer carries any
//!   sidechain lines itself. Claude Code's own cost display includes those
//!   files, so `ClaudeTranscript` tails and folds them in.
//! * Subagent identity (verified on Claude Code 2.1.304 to 2.1.325,
//!   2026-11-19): `agentId` on a line equals the `<id>` in its file name, and
//!   the meta file's `toolUseId` is the `id` of the `Agent` tool_use block
//!   that started the run, found in the session's transcripts for 43 of 45
//!   real runs. Each span is tagged with its `agentId` and each run is listed
//!   in `SessionSummary::subagent_runs` with `agentType` and `toolUseId`. The meta
//!   file's `description` is text the model wrote and is not kept.
//! * Forked subagents (`agentType: "fork"`, same versions, 5 of 5 real runs):
//!   the transcript opens with a `fork-context-ref` line, then repeats the
//!   parent's `assistant` message that holds the forking `Agent` tool_use,
//!   with the parent's `message.id` and its `usage`, then a `user` line whose
//!   `tool_result` answers that call and whose text is the fork's task. The
//!   repeated message is the parent's response, billed once and already in
//!   the parent's transcript, so a subagent parser skips any `assistant` line
//!   holding its own spawning call, and reads the answering line as the
//!   fork's prompt.
//! * A `tool_use` block in an assistant message and the `tool_result` block
//!   that answers it carry the same id in `id` / `tool_use_id`, and their
//!   lines carry the timestamps that bracket the call. That pairing is the
//!   trace: verified 240/240 on a real session.
//! * `usage.server_tool_use.web_search_requests` counts server-side web
//!   searches, billed per search on top of tokens; `web_fetch_requests` sits
//!   beside it and is free. Deduped per message id like the rest of usage.
//! * Turns and inferences are reconstructed from line order: a `user` line
//!   with no `tool_result` block is a prompt and starts a turn; any non-meta
//!   `user` line starts an inference; each `assistant` line extends that
//!   inference to its own timestamp, and one with an end-of-turn
//!   `stop_reason` ends the turn there too.
//! * The registry file has `status: "busy" | "idle"`, which is the harness's
//!   own opinion of its state and beats any transcript heuristic.
//! * A compaction writes a `system` line with `subtype: "compact_boundary"`
//!   and `compactMetadata.{preTokens,postTokens}`, then the summary as a
//!   `user` line with `isCompactSummary: true`. The boundary resets the
//!   context ledger exactly, so no halving heuristic is needed here.
//!   `compactMetadata.trigger` is `auto` or `manual`. `postTokens` is the
//!   summary alone: the next prompt also re-sends the system prompt, tools
//!   and memory files, and was about four times it on 60 real compactions
//!   (Claude Code 2.1.3xx, checked 2026-11-22). The summary text is never read.
//! * Context by source: each `tool_result` is filed under its `tool_use`'s
//!   name (the MCP server for `mcp__` tools) and sized by the growth of the
//!   next message's prompt. See `ContextLedger`.
//! * Claude Code's own cost (verified on 2.1.278 to 2.1.286, 2026-10-01): a
//!   `type: "cost-state"` line, written twice in a row when a session exits
//!   (after its last turn, before any resume), with `totalCostUSD`,
//!   `hasUnknownModelCost` and a `modelUsage` map of tokens and `costUSD` per
//!   model. It carries no timestamp. The total is cumulative across resumes
//!   and includes the subagents, whose own transcripts have no such line. It also counts requests no transcript
//!   records (Haiku calls, and 4 to 57% more cache reads on 2026-10-01's
//!   sample), so it is shown beside our figure as `HarnessCost`, never
//!   reconciled with it.
//! * Prompts (checked on 2.1.3xx, 2026-12-23, by line shape only): a
//!   non-meta, non-sidechain `user` line with no `tool_result` block and no
//!   `isCompactSummary` is either the person's or one Claude Code wrote in
//!   their place. Its text, a string or `text` blocks beside `image` blocks,
//!   tells them apart by its opening tag: `<task-notification>` (a
//!   background task finished), `<local-command-stdout>` and friends,
//!   `<bash-stdout>` / `<bash-stderr>` and `[Request interrupted` are not
//!   prompts; `<command-name>` is a slash command and `<bash-input>` a `!`
//!   shell line. Anything else is typed. Only sizes are kept
//!   (`SessionSummary::prompts`), never the text.

use super::{
    AttributeContext, HarnessAdapter, PromptKind, PromptStat, REFRESH_BUDGET_BYTES, RegistryHints, SessionSummary, SessionTracker,
    SourceStamp, SpanLog, SpanRetention, mcp_server_of, parse_rfc3339_utc,
};
use crate::jsonl::TailReader;
use crate::model::{
    Activity, Attribution, CompactionTrigger, ContextOrigin, CostBreakdown, Harness, HarnessCost, ProcNode, SpanKind, SubagentRun,
    TokenUsage,
};
use crate::pricing::{self, Table};
use crate::process::{RawProc, session_id_from_args};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn claude_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(d));
    }
    home().map(|h| h.join(".claude"))
}

pub fn sessions_dir() -> Option<PathBuf> {
    claude_dir().map(|d| d.join("sessions"))
}

pub fn projects_dir() -> Option<PathBuf> {
    claude_dir().map(|d| d.join("projects"))
}

/// Claude Code's project directory name: every character that is not
/// ASCII alphanumeric becomes `-`, so `/Users/a/x.y` is `-Users-a-x-y`.
pub fn encode_project_path(p: &Path) -> String {
    p.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

pub fn transcript_path(cwd: &Path, session_id: &str) -> Option<PathBuf> {
    projects_dir().map(|d| d.join(encode_project_path(cwd)).join(format!("{session_id}.jsonl")))
}

/// One `~/.claude/sessions/<pid>.json`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PidSession {
    pub pid: u32,
    pub session_id: String,
    pub cwd: PathBuf,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub entrypoint: Option<String>,
    #[serde(default)]
    pub started_at: Option<u64>,
    #[serde(default)]
    pub updated_at: Option<u64>,
}

impl PidSession {
    pub fn started(&self) -> Option<SystemTime> {
        self.started_at.map(|ms| UNIX_EPOCH + Duration::from_millis(ms))
    }
}

/// Read every registry file. Stale files for dead pids are returned too; the
/// caller reconciles against the process table.
pub fn read_pid_sessions() -> Vec<PidSession> {
    let Some(dir) = sessions_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        if let Ok(s) = std::fs::read_to_string(&p)
            && let Ok(ps) = serde_json::from_str::<PidSession>(&s)
        {
            out.push(ps);
        }
    }
    out
}

/// Transcripts modified after `since`, across all projects.
pub fn recent_transcripts(since: SystemTime) -> Vec<PathBuf> {
    let Some(dir) = projects_dir() else { return Vec::new() };
    let Ok(projects) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out = Vec::new();
    for proj in projects.flatten() {
        let Ok(files) = std::fs::read_dir(proj.path()) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            if let Ok(md) = f.metadata()
                && md.modified().map(|m| m >= since).unwrap_or(false)
            {
                out.push(p);
            }
        }
    }
    out
}

/// Fallback attribution when the registry has no entry: the transcript in
/// the cwd's project directory created closest after the process start.
pub fn guess_transcript(cwd: &Path, proc_start: SystemTime) -> Option<PathBuf> {
    let dir = projects_dir()?.join(encode_project_path(cwd));
    let rd = std::fs::read_dir(&dir).ok()?;
    let slack = Duration::from_secs(15);
    let mut best: Option<(Duration, PathBuf)> = None;
    for f in rd.flatten() {
        let p = f.path();
        if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
            continue;
        }
        // A file we cannot stat is skipped, not fatal: one unreadable
        // transcript must not abandon attribution for the whole directory.
        let Ok(md) = f.metadata() else { continue };
        let Ok(created) = md.created().or_else(|_| md.modified()) else { continue };
        if created + slack < proc_start {
            continue;
        }
        let gap = created.duration_since(proc_start).unwrap_or(Duration::ZERO);
        if best.as_ref().map(|(g, _)| gap < *g).unwrap_or(true) {
            best = Some((gap, p));
        }
    }
    best.map(|(_, p)| p)
}

/// Older Claude Code versions stored subagent transcripts as `agent-<id>.jsonl`
/// next to the parent session; they are not sessions of their own. Current
/// versions nest them under `<session>/subagents/`, where the directory walk
/// does not look, and `ClaudeTranscript` folds them into the parent.
pub fn is_subagent_transcript(p: &Path) -> bool {
    p.file_name().and_then(|f| f.to_str()).map(|f| f.starts_with("agent-")).unwrap_or(false)
}

/// The Claude Code adapter: the registry first, then the command line, then
/// the cwd heuristic. See the module notes for the layout it reads.
#[derive(Default)]
pub struct ClaudeAdapter {
    recent: Vec<PathBuf>,
    registry: HashMap<u32, PidSession>,
}

impl HarnessAdapter for ClaudeAdapter {
    fn harness(&self) -> Harness {
        Harness::Claude
    }

    fn rescan(&mut self, since: SystemTime) {
        self.recent = recent_transcripts(since);
    }

    /// The registry is re-read every pass: it is a handful of small files and
    /// its `status` is what the state column shows.
    fn prepare(&mut self, _roots: &[&ProcNode], _by_pid: &HashMap<u32, &RawProc>) {
        self.registry = read_pid_sessions().into_iter().map(|s| (s.pid, s)).collect();
    }

    fn hints(&self, pid: u32) -> Option<RegistryHints> {
        self.registry.get(&pid).map(|r| RegistryHints {
            name: r.name.clone(),
            session_id: Some(r.session_id.clone()),
            cwd: Some(r.cwd.clone()),
            version: r.version.clone(),
            status: r.status.clone(),
        })
    }

    fn attribute(&self, root: &ProcNode, raw: Option<&RawProc>, ctx: &AttributeContext) -> (Vec<PathBuf>, Attribution) {
        if let Some(reg) = self.registry.get(&root.pid)
            && let Some(p) = transcript_path(&reg.cwd, &reg.session_id)
        {
            return (vec![p], Attribution::HarnessRegistry);
        }
        if let (Some(raw), Some(cwd)) = (raw, ctx.cwd)
            && let Some(id) = session_id_from_args(&raw.cmd)
            && let Some(p) = transcript_path(cwd, &id)
            && p.exists()
        {
            return (vec![p], Attribution::CommandLine);
        }
        if let Some(cwd) = ctx.cwd
            && let Some(p) = guess_transcript(cwd, ctx.proc_start)
            && !ctx.attached.contains(&p)
        {
            return (vec![p], Attribution::CwdHeuristic);
        }
        (Vec::new(), Attribution::None)
    }

    fn unowned(&self, attached: &HashSet<PathBuf>) -> Vec<PathBuf> {
        self.recent.iter().filter(|p| !attached.contains(*p) && !is_subagent_transcript(p)).cloned().collect()
    }

    fn open(&self, path: &Path, spans: SpanRetention) -> Box<dyn SessionTracker> {
        Box::new(ClaudeTranscript::new(path).with_spans(spans))
    }

    /// Every line carries `sessionId`; so does Gemini's metadata line, which
    /// has a `projectHash` beside it that no Claude Code line has.
    fn detect(&self, path: &Path) -> bool {
        super::head_lines(path)
            .iter()
            .any(|v| (v.get("sessionId").is_some() || v.get("parentUuid").is_some()) && v.get("projectHash").is_none())
    }

    /// The session id is the file stem.
    fn transcripts(&self) -> Vec<(String, PathBuf)> {
        recent_transcripts(SystemTime::UNIX_EPOCH)
            .into_iter()
            .filter(|p| !is_subagent_transcript(p))
            .map(|p| (p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), p))
            .collect()
    }

    /// The transcript and every subagent transcript folded into it, since a
    /// subagent can write after the parent's last line.
    fn stamp(&self, path: &Path) -> Option<SourceStamp> {
        let main = SourceStamp::of_file(path)?;
        let subs = subagents_dir(path).and_then(|d| std::fs::read_dir(d).ok());
        Some(subs.into_iter().flatten().flatten().filter_map(|e| SourceStamp::of_file(&e.path())).fold(main, SourceStamp::with))
    }
}

/// Where Claude Code keeps a session's subagent transcripts: one
/// `agent-<id>.jsonl` per Agent-tool call, next to an `agent-<id>.meta.json`
/// naming the agent type and the `toolUseId` that spawned it.
pub fn subagents_dir(transcript: &Path) -> Option<PathBuf> {
    let stem = transcript.file_stem()?;
    Some(transcript.with_file_name(stem).join("subagents"))
}

/// One JSONL file being tailed into a `SessionSummary`: the main transcript,
/// or one subagent's.
struct Parser {
    reader: TailReader,
    summary: SessionSummary,
    /// Dedupe state: the last API message id seen and what it contributed.
    last_msg_id: Option<String>,
    last_contrib: Contrib,
    /// The inference and turn spans currently being extended, by id, and the
    /// counters that name them.
    inference: Option<String>,
    turn: Option<String>,
    inferences: u64,
    turns: u64,
    /// Timestamp of the previous line, so a turn abandoned mid-way can be
    /// ended where activity actually stopped rather than at the next prompt,
    /// which may be days later.
    prev_ts: Option<SystemTime>,
    /// The message ids that first ended the current inference and turn. Only
    /// further blocks of that same message may move the end; a different
    /// message is a different reply, and must not stretch a span that was
    /// already over, which a reply to a slash command hours later would.
    inference_ended_by: Option<String>,
    turn_ended_by: Option<String>,
    /// Tool calls awaiting their result, by call id: the result names only
    /// the id, and the name is what the context ledger files it under and,
    /// for an MCP tool, what its `is_error` is charged to.
    pending_tools: HashMap<String, String>,
    /// The first `agentId` a sidechain line named: the subagent a subagent
    /// transcript belongs to.
    agent_id: Option<String>,
    /// For a subagent transcript, the id of the call that spawned it, from
    /// its meta file. A line holding that call is the parent's, repeated.
    spawned_by: Option<String>,
}

/// What one API message added to the summary, so the next line of the same
/// message can replace it.
#[derive(Debug, Clone, Copy, Default)]
struct Contrib {
    usage: TokenUsage,
    cost: CostBreakdown,
    unpriced: u64,
    searches: u64,
}

impl Parser {
    fn new(path: impl Into<PathBuf>, spans: SpanRetention) -> Self {
        Parser {
            reader: TailReader::new(path),
            summary: SessionSummary { harness: Some(Harness::Claude), folds_child_usage: true, spans: spans.log(), ..Default::default() },
            last_msg_id: None,
            last_contrib: Contrib::default(),
            inference: None,
            turn: None,
            inferences: 0,
            turns: 0,
            prev_ts: None,
            inference_ended_by: None,
            turn_ended_by: None,
            pending_tools: HashMap::new(),
            agent_id: None,
            spawned_by: None,
        }
    }

    /// Returns how many lines were ingested and whether more are waiting.
    fn refresh(&mut self, prices: &Table) -> anyhow::Result<(usize, bool)> {
        let (lines, more) = self.reader.read_new_lines(REFRESH_BUDGET_BYTES)?;
        for l in &lines {
            self.ingest(l, prices);
        }
        Ok((lines.len(), more))
    }

    fn ingest(&mut self, line: &str, prices: &Table) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str).and_then(parse_rfc3339_utc) {
            if self.summary.started_at.is_none() {
                self.summary.started_at = Some(ts);
            }
            self.summary.last_activity = Some(ts);
        }
        if self.summary.session_id.is_none() {
            self.summary.session_id = v.get("sessionId").and_then(Value::as_str).map(str::to_string);
        }
        if self.summary.cwd.is_none() {
            self.summary.cwd = v.get("cwd").and_then(Value::as_str).map(PathBuf::from);
        }
        if self.summary.harness_version.is_none() {
            self.summary.harness_version = v.get("version").and_then(Value::as_str).map(str::to_string);
        }
        let sidechain = v.get("isSidechain").and_then(Value::as_bool).unwrap_or(false);
        let agent = v.get("agentId").and_then(Value::as_str).filter(|_| sidechain);
        self.summary.spans.set_agent(agent);
        if self.agent_id.is_none() {
            self.agent_id = agent.map(str::to_string);
        }
        let is_meta = v.get("isMeta").and_then(Value::as_bool).unwrap_or(false);
        let ts = v.get("timestamp").and_then(Value::as_str).and_then(parse_rfc3339_utc);
        match kind {
            "assistant" => {
                self.ingest_assistant(&v, sidechain, ts, prices);
                if let Some(h) = &mut self.summary.harness_cost {
                    h.current = false;
                }
            }
            "user" if !is_meta => {
                // Either a prompt or a tool_result: in both cases the model owes a response.
                self.summary.activity = Activity::Working;
                if let Some(ts) = ts {
                    let answered = self.close_spans(&v, ts);
                    if !answered {
                        self.begin_turn(ts, sidechain);
                    }
                    self.begin_inference(ts, sidechain);
                }
                let compact_summary = v.get("isCompactSummary").and_then(Value::as_bool).unwrap_or(false);
                if !sidechain && !compact_summary && !answers_a_tool(&v) {
                    self.summary.prompts.extend(prompt_stat(&v, ts));
                }
            }
            // A meta line (a slash command's output, an injected caveat) is
            // not a prompt and says nothing about state, but the model may
            // reply to it, and that reply is an inference. If it never comes,
            // the next submission drops the span.
            "user" => {
                if let Some(ts) = ts {
                    self.begin_inference(ts, sidechain);
                }
            }
            "system" if v.get("subtype").and_then(Value::as_str) == Some("compact_boundary") => {
                // Only the sizes and the trigger; the summary that follows is
                // the conversation in prose and is never read (RFC-110 D7).
                let meta = v.get("compactMetadata");
                let num = |k: &str| meta.and_then(|m| m.get(k)).and_then(Value::as_u64);
                let trigger = match meta.and_then(|m| m.get("trigger")).and_then(Value::as_str) {
                    Some("auto") => CompactionTrigger::Auto,
                    Some("manual") => CompactionTrigger::Manual,
                    _ => CompactionTrigger::Unknown,
                };
                self.summary.context.compacted_at(ts, trigger, num("preTokens"), num("postTokens"));
            }
            "cost-state" => {
                if let Some(usd) = v.get("totalCostUSD").and_then(Value::as_f64) {
                    self.summary.harness_cost = Some(HarnessCost {
                        usd,
                        lower_bound: v.get("hasUnknownModelCost").and_then(Value::as_bool).unwrap_or(false),
                        as_of: self.summary.last_activity,
                        current: true,
                    });
                }
            }
            _ => {}
        }
        if ts.is_some() {
            self.prev_ts = ts;
        }
    }

    /// A human prompt starts a turn. A previous turn the model never ended
    /// (the user interrupted it, or closed the session) is ended where the
    /// last line before this prompt was written, not at the prompt itself.
    fn begin_turn(&mut self, ts: SystemTime, sidechain: bool) {
        if let Some(id) = self.turn.take()
            && self.summary.spans.open_of_kind(SpanKind::Turn).is_some_and(|s| s.id == id)
        {
            let ended = self.prev_ts.unwrap_or(ts).min(ts);
            self.summary.spans.end_at(&id, ended);
        }
        self.turns += 1;
        let id = format!("turn:{}", self.turns);
        self.summary.spans.open_kind(id.clone(), "turn".into(), ts, sidechain, SpanKind::Turn);
        self.turn = Some(id);
        self.turn_ended_by = None;
    }

    /// Anything submitted to the model starts an inference: the span grows
    /// with each block of the reply and ends at the last one. A submission
    /// that got no reply before the next one (a message queued mid-turn, an
    /// interrupted request) was not an inference and is dropped.
    fn begin_inference(&mut self, ts: SystemTime, sidechain: bool) {
        if let Some(id) = self.inference.take() {
            self.summary.spans.discard_open(&id);
        }
        self.inferences += 1;
        let id = format!("inference:{}", self.inferences);
        self.summary.spans.open_kind(id.clone(), "inference".into(), ts, sidechain, SpanKind::Inference);
        self.inference = Some(id);
        self.inference_ended_by = None;
    }

    /// Whether a block of message `id` may move the end of a span that
    /// `ended_by` records as first ended by some message. The first ending
    /// message claims the span; any other message is a different reply.
    fn may_extend(ended_by: &mut Option<String>, id: Option<&str>) -> bool {
        match (ended_by.as_deref(), id) {
            (None, Some(id)) => {
                *ended_by = Some(id.to_string());
                true
            }
            (None, None) => true,
            (Some(e), Some(id)) => e == id,
            (Some(_), None) => false,
        }
    }

    /// A user line answering tool calls: every `tool_result` block closes a
    /// span. Returns whether the line answered any, which is what separates a
    /// tool result from a fresh prompt.
    fn close_spans(&mut self, v: &Value, ts: SystemTime) -> bool {
        let Some(content) = v.pointer("/message/content").and_then(Value::as_array) else { return false };
        let mut answered = false;
        for b in content {
            if b.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let id = b.get("tool_use_id").and_then(Value::as_str);
            // The answer to the call that forked this subagent carries the
            // fork's task: a prompt, not a tool result.
            if id.is_some() && id == self.spawned_by.as_deref() {
                continue;
            }
            answered = true;
            let Some(id) = id else { continue };
            let error = b.get("is_error").and_then(Value::as_bool).unwrap_or(false);
            self.summary.spans.close(id, ts, error);
            let name = self.pending_tools.remove(id).unwrap_or_else(|| "tool".into());
            match mcp_server_of(&name) {
                Some(server) => {
                    if error {
                        self.summary.mcp.entry(server.to_string()).or_default().errors += 1;
                    }
                    self.summary.context.result(id, ContextOrigin::Mcp, server);
                }
                None => self.summary.context.result(id, ContextOrigin::Tool, &name),
            }
        }
        answered
    }

    fn ingest_assistant(&mut self, v: &Value, sidechain: bool, ts: Option<SystemTime>, prices: &Table) {
        let Some(msg) = v.get("message") else { return };
        // A fork's transcript repeats the parent's message that forked it.
        // The parent's transcript has it, with its usage and its call.
        if let Some(spawn) = self.spawned_by.as_deref()
            && msg.get("content").and_then(Value::as_array).is_some_and(|c| {
                c.iter().any(|b| {
                    b.get("type").and_then(Value::as_str) == Some("tool_use") && b.get("id").and_then(Value::as_str) == Some(spawn)
                })
            })
        {
            return;
        }
        let id = msg.get("id").and_then(Value::as_str).map(str::to_string);
        let model = msg.get("model").and_then(Value::as_str).unwrap_or("");
        if !model.is_empty() && model != "<synthetic>" {
            self.summary.model = Some(model.to_string());
        }
        if let Some(content) = msg.get("content").and_then(Value::as_array) {
            let calls = content.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"));
            for b in calls {
                self.summary.tool_calls += 1;
                let name = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                if let Some(server) = mcp_server_of(name) {
                    let u = self.summary.mcp.entry(server.to_string()).or_default();
                    u.calls += 1;
                    u.last_call = u.last_call.max(ts);
                }
                if let Some(id) = b.get("id").and_then(Value::as_str) {
                    self.pending_tools.insert(id.to_string(), name.to_string());
                }
                if let (Some(ts), Some(id)) = (ts, b.get("id").and_then(Value::as_str)) {
                    self.summary.spans.open(id.to_string(), name.to_string(), ts, sidechain);
                }
            }
        }
        // Every block of the reply extends the inference to where it landed.
        // A `<synthetic>` message is written by the harness, not the model
        // (a resume notice, say, days after the last real line), so it ends
        // nothing.
        let synthetic = model == "<synthetic>";
        if let (Some(ts), Some(span), false) = (ts, self.inference.as_deref(), synthetic) {
            if Self::may_extend(&mut self.inference_ended_by, id.as_deref()) {
                self.summary.spans.end_at(span, ts);
            } else {
                self.inference = None;
            }
        }
        match msg.get("stop_reason").and_then(Value::as_str) {
            Some("end_turn") | Some("stop_sequence") | Some("max_tokens") | Some("refusal") => {
                self.summary.activity = Activity::Waiting;
                // The turn ends with the reply's last block; each block of the
                // ending message moves the end, since all of them carry the
                // stop reason.
                if let (Some(ts), Some(span), false) = (ts, self.turn.as_deref(), synthetic) {
                    if Self::may_extend(&mut self.turn_ended_by, id.as_deref()) {
                        self.summary.spans.end_at(span, ts);
                    } else {
                        self.turn = None;
                    }
                }
            }
            _ => self.summary.activity = Activity::Working,
        }

        // Health is judged on the record being present but unreadable, which is
        // what a renamed field looks like from in here.
        if !same_message_id(id.as_deref(), self.last_msg_id.as_deref()) {
            self.summary.health.billable_messages += 1;
        }
        let usage = match msg.get("usage") {
            Some(u) => {
                let parsed = parse_usage(u);
                self.summary.health.usage_records += 1;
                if parsed.total() == 0 {
                    self.summary.health.empty_usage_records += 1;
                }
                parsed
            }
            None => TokenUsage::default(),
        };
        let price = prices.lookup(model);
        // Web searches are billed per search on top of the tokens; the usage
        // record carries the count. Web fetches are in the same record and free.
        let searches = msg.pointer("/usage/server_tool_use/web_search_requests").and_then(Value::as_u64).unwrap_or(0);
        let mut cost = price.map(|p| p.breakdown(&usage)).unwrap_or_default();
        cost.web_search = prices.web_search_cost(searches);
        let unpriced = if price.is_none() { usage.total() } else { 0 };

        let same_message = id.is_some() && id == self.last_msg_id;
        if same_message {
            // Replace the previous contribution from this id with the latest one.
            let c = self.last_contrib;
            self.summary.usage.sub(&c.usage);
            self.summary.cost_usd -= c.cost.total();
            self.summary.cost_breakdown.sub(&c.cost);
            self.summary.unpriced_tokens = self.summary.unpriced_tokens.saturating_sub(c.unpriced);
            self.summary.web_searches = self.summary.web_searches.saturating_sub(c.searches);
        } else {
            self.summary.turns += 1;
            if sidechain {
                self.summary.subagent_turns += 1;
            }
            // Every line of a message repeats its usage; the first one sizes
            // whatever was submitted since the previous message.
            self.summary.context.response_at(&usage, &cost, ts);
        }
        self.summary.usage.add(&usage);
        self.summary.cost_usd += cost.total();
        self.summary.cost_breakdown.add(&cost);
        self.summary.unpriced_tokens += unpriced;
        self.summary.web_searches += searches;
        self.last_msg_id = id;
        self.last_contrib = Contrib { usage, cost, unpriced, searches };
    }
}

/// A Claude Code session: the main transcript plus every subagent transcript
/// under its `subagents/` directory, folded into one summary.
///
/// Claude Code bills a subagent's API calls to the session that spawned it
/// and shows them in its own cost display, but writes them to a separate
/// file, so a session that used the Agent tool reads low if only the main
/// transcript is counted. Each subagent file is tailed like the main one and
/// its tokens, cost, turns, tool calls and spans are added to the parent's.
/// A subagent may run a different model from its parent; each line is priced
/// by the model it names, so that is handled without special casing.
pub struct ClaudeTranscript {
    main: Parser,
    /// Keyed by path, so a directory listing adds each subagent once.
    subagents: BTreeMap<PathBuf, Parser>,
    /// What each subagent's meta file says, keyed like `subagents`. Read once,
    /// when the file first parses: both fields are written at spawn.
    meta: BTreeMap<PathBuf, SubagentMeta>,
    prices: &'static Table,
    retention: SpanRetention,
    /// The fold of `main` and `subagents`, rebuilt whenever any of them read
    /// a line. Cheap: a clone of the main summary and a merge of the span logs.
    summary: SessionSummary,
}

impl ClaudeTranscript {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let retention = SpanRetention::Recent;
        ClaudeTranscript {
            main: Parser::new(path, retention),
            subagents: BTreeMap::new(),
            meta: BTreeMap::new(),
            prices: pricing::table(),
            retention,
            summary: SessionSummary { harness: Some(Harness::Claude), folds_child_usage: true, ..Default::default() },
        }
    }

    /// Price with this table instead of the process-wide one. Lets a test
    /// assert a cost without the developer's own price file changing it.
    pub fn with_prices(mut self, prices: &'static Table) -> Self {
        self.prices = prices;
        self
    }

    /// Keep every span instead of the newest `MAX_SPANS`. See `SpanRetention`.
    pub fn with_spans(mut self, retention: SpanRetention) -> Self {
        self.retention = retention;
        self.main.summary.spans = retention.log();
        for p in self.subagents.values_mut() {
            p.summary.spans = retention.log();
        }
        self
    }

    pub fn set_registry_hints(&mut self, ps: &PidSession) {
        let s = &mut self.main.summary;
        s.session_id.get_or_insert_with(|| ps.session_id.clone());
        s.cwd.get_or_insert_with(|| ps.cwd.clone());
        if ps.version.is_some() {
            s.harness_version = ps.version.clone();
        }
        if s.started_at.is_none() {
            s.started_at = ps.started();
        }
        self.fold();
    }

    /// Pick up subagent transcripts that appeared since the last look. One
    /// directory listing per refresh; the directory is small and usually
    /// absent, so this is a single failed `open` for most sessions.
    fn discover_subagents(&mut self) {
        let Some(dir) = subagents_dir(self.main.reader.path()) else { return };
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            if !self.meta.contains_key(&p)
                && let Some(m) = SubagentMeta::read(&p)
            {
                self.meta.insert(p.clone(), m);
            }
            if !self.subagents.contains_key(&p) {
                let mut parser = Parser::new(&p, self.retention);
                parser.spawned_by = self.meta.get(&p).and_then(|m| m.tool_use_id.clone());
                self.subagents.insert(p, parser);
            }
        }
    }

    /// One `SubagentRun` per subagent transcript, oldest first.
    fn runs(&self) -> Vec<SubagentRun> {
        let mut runs: Vec<SubagentRun> = self
            .subagents
            .iter()
            .filter_map(|(path, c)| {
                let t = &c.summary;
                let id = c
                    .agent_id
                    .clone()
                    .or_else(|| path.file_stem().and_then(|f| f.to_str()).and_then(|f| f.strip_prefix("agent-")).map(str::to_string))?;
                let meta = self.meta.get(path).cloned().unwrap_or_default();
                Some(SubagentRun {
                    id,
                    agent_type: meta.agent_type,
                    spawned_by: meta.tool_use_id,
                    model: t.model.clone(),
                    started_at: t.started_at,
                    last_activity: t.last_activity,
                    tokens: t.usage.total(),
                    cost_usd: t.cost_usd,
                    unpriced_tokens: t.unpriced_tokens,
                    tool_calls: t.tool_calls,
                    context_points: t.context.points().to_vec(),
                    compactions: t.context.compactions().to_vec(),
                })
            })
            .collect();
        runs.sort_by(|a, b| a.started_at.cmp(&b.started_at).then_with(|| a.id.cmp(&b.id)));
        runs
    }

    fn fold(&mut self) {
        let mut s = self.main.summary.clone();
        for c in self.subagents.values() {
            let t = &c.summary;
            s.usage.add(&t.usage);
            s.cost_usd += t.cost_usd;
            s.cost_breakdown.add(&t.cost_breakdown);
            s.unpriced_tokens += t.unpriced_tokens;
            s.turns += t.turns;
            s.subagent_turns += t.subagent_turns;
            s.tool_calls += t.tool_calls;
            s.web_searches += t.web_searches;
            s.health.billable_messages += t.health.billable_messages;
            s.health.usage_records += t.health.usage_records;
            s.health.empty_usage_records += t.health.empty_usage_records;
            s.last_activity = s.last_activity.max(t.last_activity);
            for (server, u) in &t.mcp {
                s.mcp.entry(server.clone()).or_default().add(u);
            }
            s.context.merge(&t.context);
            // A subagent that wrote after the record ran after that exit.
            if let Some(h) = &mut s.harness_cost
                && t.last_activity > h.as_of
                && t.health.usage_records > 0
            {
                h.current = false;
            }
        }
        if !self.subagents.is_empty() {
            let logs = std::iter::once(&self.main.summary.spans).chain(self.subagents.values().map(|c| &c.summary.spans));
            s.spans = SpanLog::merged(logs, self.main.summary.spans.cap());
            s.subagent_runs = self.runs();
        }
        self.summary = s;
    }
}

/// Whether a `user` line carries a tool result, which makes it the answer
/// to a call and not something the person sent.
fn answers_a_tool(v: &Value) -> bool {
    v.pointer("/message/content")
        .and_then(Value::as_array)
        .is_some_and(|c| c.iter().any(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")))
}

/// The prompt a non-meta `user` line holds, measured, or none when the line
/// is something Claude Code wrote in the person's place. See the format
/// notes on prompts.
fn prompt_stat(v: &Value, at: Option<SystemTime>) -> Option<PromptStat> {
    let content = v.pointer("/message/content")?;
    let (text, images) = match content {
        Value::String(s) => (s.clone(), 0),
        Value::Array(blocks) => {
            let text: Vec<&str> = blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect();
            let images = blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("image")).count();
            (text.join("\n"), images)
        }
        _ => return None,
    };
    let t = text.trim_start();
    const NOT_THE_PERSON: [&str; 7] = [
        "<task-notification",
        "<local-command-stdout",
        "<local-command-stderr",
        "<local-command-caveat",
        "<bash-stdout",
        "<bash-stderr",
        "[Request interrupted",
    ];
    if NOT_THE_PERSON.iter().any(|p| t.starts_with(p)) {
        return None;
    }
    if t.starts_with("<command-name>") || t.starts_with("<command-message>") {
        let name = tag_inner(t, "command-name").unwrap_or("");
        let args = tag_inner(t, "command-args").unwrap_or("");
        return Some(PromptStat::measure(at, PromptKind::Command, &format!("{name} {args}"), images));
    }
    if let Some(cmd) = tag_inner(t, "bash-input").filter(|_| t.starts_with("<bash-input>")) {
        return Some(PromptStat::measure(at, PromptKind::Shell, cmd, images));
    }
    if t.is_empty() && images == 0 {
        return None;
    }
    Some(PromptStat::measure(at, PromptKind::Typed, &text, images))
}

/// The text between `<tag>` and `</tag>`, if both are there.
fn tag_inner<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = s.find(&open)? + open.len();
    let end = s[start..].find(&format!("</{tag}>"))? + start;
    Some(&s[start..end])
}

/// The two fields kept from `agent-<id>.meta.json`. The file also holds the
/// task description the model wrote for the subagent, which is prompt content
/// and is dropped by the parse.
#[derive(Debug, Clone, Default, Deserialize)]
struct SubagentMeta {
    #[serde(rename = "agentType", default)]
    agent_type: Option<String>,
    #[serde(rename = "toolUseId", default)]
    tool_use_id: Option<String>,
}

impl SubagentMeta {
    /// The meta file beside a subagent transcript, if it is there and parses.
    fn read(transcript: &Path) -> Option<SubagentMeta> {
        let text = std::fs::read_to_string(transcript.with_extension("meta.json")).ok()?;
        serde_json::from_str(&text).ok()
    }
}

fn same_message_id(a: Option<&str>, b: Option<&str>) -> bool {
    matches!((a, b), (Some(x), Some(y)) if x == y)
}

fn parse_usage(u: &Value) -> TokenUsage {
    let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    let cache_write_total = g("cache_creation_input_tokens");
    let (w1h, w5m) = match u.get("cache_creation") {
        Some(cc) => (
            cc.get("ephemeral_1h_input_tokens").and_then(Value::as_u64).unwrap_or(0),
            cc.get("ephemeral_5m_input_tokens").and_then(Value::as_u64).unwrap_or(0),
        ),
        None => (0, 0),
    };
    // Older transcripts have only the total; treat it as 5-minute writes.
    let (w1h, w5m) = if w1h + w5m == 0 { (0, cache_write_total) } else { (w1h, w5m) };
    TokenUsage {
        input: g("input_tokens"),
        cache_write_5m: w5m,
        cache_write_1h: w1h,
        // Claude Code records the TTL, so nothing is ever unsplit here.
        cache_write_unsplit: 0,
        cache_read: g("cache_read_input_tokens"),
        output: g("output_tokens"),
    }
}

impl SessionTracker for ClaudeTranscript {
    fn refresh(&mut self) -> anyhow::Result<bool> {
        let (mut ingested, mut more) = self.main.refresh(self.prices)?;
        self.discover_subagents();
        for c in self.subagents.values_mut() {
            // One unreadable subagent file must not take the session with it.
            if let Ok((n, m)) = c.refresh(self.prices) {
                ingested += n;
                more |= m;
            }
        }
        if ingested > 0 || self.summary.session_id.is_none() {
            self.fold();
        }
        Ok(more)
    }

    fn summary(&self) -> &SessionSummary {
        &self.summary
    }

    fn path(&self) -> &Path {
        self.main.reader.path()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn measures_the_persons_prompts_and_skips_what_claude_code_wrote() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-prompts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let user = |content: &str, extra: &str| {
            format!(
                r#"{{"type":"user","timestamp":"2026-12-23T09:00:00.000Z","sessionId":"abc","cwd":"/tmp/p"{extra},"message":{{"role":"user","content":{content}}}}}"#
            )
        };
        for line in [
            user(r#""fix the test""#, ""),
            user(r#"[{"type":"text","text":"what is this"},{"type":"image","source":{}}]"#, ""),
            user(
                r#""<command-name>/compact</command-name>\n<command-message>compact</command-message>\n<command-args>keep tests</command-args>""#,
                "",
            ),
            user(r#""<bash-input>git status</bash-input>""#, ""),
            user(r#""before <pasted_content id=\"1\">a\nb</pasted_content>""#, ""),
            // Not the person's.
            user(r#""<task-notification>done</task-notification>""#, ""),
            user(r#""<local-command-stdout>ok</local-command-stdout>""#, ""),
            user(r#""<bash-stdout>clean</bash-stdout><bash-stderr></bash-stderr>""#, ""),
            user(r#"[{"type":"text","text":"[Request interrupted by user]"}]"#, ""),
            user(r#""summary of the conversation""#, r#","isCompactSummary":true"#),
            user(r#""caveat""#, r#","isMeta":true"#),
            user(r#""a subagent's task""#, r#","isSidechain":true,"agentId":"x""#),
            user(r#"[{"type":"tool_result","tool_use_id":"t1","content":"out"}]"#, ""),
        ] {
            writeln!(f, "{line}").unwrap();
        }
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        let p = &t.summary().prompts;
        let kinds: Vec<_> = p.iter().map(|p| p.kind).collect();
        use PromptKind::*;
        assert_eq!(kinds, [Typed, Typed, Command, Shell, Typed]);
        assert_eq!((p[0].chars, p[0].words, p[0].lines), (12, 3, 1));
        assert_eq!(p[1].images, 1);
        assert_eq!(p[2].chars, "/compact keep tests".len() as u32, "the command and its arguments, not the tags");
        assert_eq!(p[3].chars, 10);
        assert!(p[4].pasted && !p[0].pasted);
        assert!(p.iter().all(|p| p.at == parse_rfc3339_utc("2026-12-23T09:00:00.000Z")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encodes_paths_like_claude_code() {
        assert_eq!(
            encode_project_path(Path::new("/Users/atlas/Documents/orbital/forge/agent-top")),
            "-Users-atlas-Documents-orbital-forge-agent-top"
        );
        assert_eq!(encode_project_path(Path::new("/tmp/a.b_c")), "-tmp-a-b-c");
    }

    #[test]
    fn dedupes_usage_by_message_id_and_tracks_state() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let usage = r#"{"input_tokens":2,"cache_creation_input_tokens":100,"cache_read_input_tokens":1000,"output_tokens":50,"cache_creation":{"ephemeral_1h_input_tokens":100,"ephemeral_5m_input_tokens":0}}"#;
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:00.000Z","sessionId":"abc","cwd":"/tmp/p","message":{{"role":"user","content":"hi"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","message":{{"id":"msg_1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"text","text":"x"}}],"usage":{usage}}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:02.000Z","message":{{"id":"msg_1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","name":"Bash"}}],"usage":{usage}}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        let s = t.summary();
        assert_eq!(s.turns, 1);
        assert_eq!(s.tool_calls, 1);
        assert_eq!(s.usage.total(), 1152);
        assert_eq!(s.activity, Activity::Working);
        assert_eq!(s.session_id.as_deref(), Some("abc"));
        // sonnet-5: 2*2 + 100*4 + 1000*0.2 + 50*10 = 4 + 400 + 200 + 500 = 1104 micro-dollars
        assert!((s.cost_usd - 0.001104).abs() < 1e-9);
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:03.000Z","message":{{"id":"msg_2","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        t.refresh().unwrap();
        assert_eq!(t.summary().turns, 2);
        assert_eq!(t.summary().activity, Activity::Waiting);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_claude_codes_own_cost_beside_ours_and_never_in_it() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-cost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-10-01T07:00:01.000Z","sessionId":"abc","message":{{"id":"msg_1","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{{"input_tokens":1000000,"output_tokens":0}}}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        assert_eq!(t.summary().harness_cost, None, "no record, no figure");

        // Written twice in a row, with no timestamp of its own.
        let state = r#"{"type":"cost-state","sessionId":"abc","totalCostUSD":2.5,"hasUnknownModelCost":false,"modelUsage":{}}"#;
        writeln!(f, "{state}\n{state}").unwrap();
        t.refresh().unwrap();
        let s = t.summary();
        let h = s.harness_cost.expect("read");
        assert_eq!(h.usd, 2.5);
        assert!(!h.lower_bound);
        assert!(h.current, "nothing has run since it was written");
        assert_eq!(h.as_of, parse_rfc3339_utc("2026-10-01T07:00:01.000Z"), "dated by the line before it");
        assert!((s.cost_usd - 2.0).abs() < 1e-9, "our figure is still the transcript at list price");

        // The newest record wins, and an unpriced model makes it a floor.
        writeln!(f, r#"{{"type":"cost-state","totalCostUSD":3.75,"hasUnknownModelCost":true}}"#).unwrap();
        t.refresh().unwrap();
        let h = t.summary().harness_cost.unwrap();
        assert_eq!((h.usd, h.lower_bound), (3.75, true));

        // A subagent that finished before the record is inside it.
        let subs = subagents_dir(&path).unwrap();
        std::fs::create_dir_all(&subs).unwrap();
        let reply = |ts: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{ts}","isSidechain":true,"message":{{"id":"m_{ts}","model":"claude-sonnet-5","stop_reason":"end_turn","content":[],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#
            )
        };
        std::fs::write(subs.join("agent-a.jsonl"), reply("2026-10-01T06:59:00.000Z") + "\n").unwrap();
        t.refresh().unwrap();
        assert!(t.summary().harness_cost.unwrap().current);

        // One that ran after it is not, and neither is the resumed session's next reply.
        std::fs::write(subs.join("agent-b.jsonl"), reply("2026-10-01T09:00:00.000Z") + "\n").unwrap();
        t.refresh().unwrap();
        assert!(!t.summary().harness_cost.unwrap().current, "the subagent ran after the exit");
        std::fs::remove_file(subs.join("agent-b.jsonl")).unwrap();
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        assert!(t.summary().harness_cost.unwrap().current);
        writeln!(f, "{}", reply("2026-10-01T09:30:00.000Z").replace(r#""isSidechain":true,"#, "")).unwrap();
        t.refresh().unwrap();
        let h = t.summary().harness_cost.unwrap();
        assert!(!h.current, "a resumed session's usage since is not in it");
        assert_eq!(h.usd, 3.75, "and the figure itself is unchanged until the next exit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn counts_calls_per_mcp_server_and_their_errors() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","message":{{"id":"m1","model":"claude-sonnet-5","content":[{{"type":"tool_use","id":"t1","name":"mcp__filesystem__read_file"}},{{"type":"tool_use","id":"t2","name":"mcp__chrome-devtools__take_screenshot"}},{{"type":"tool_use","id":"t3","name":"Bash"}}]}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:02.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1"}},{{"type":"tool_result","tool_use_id":"t2","is_error":true}},{{"type":"tool_result","tool_use_id":"t3","is_error":true}}]}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:05.000Z","message":{{"id":"m2","model":"claude-sonnet-5","content":[{{"type":"tool_use","id":"t4","name":"mcp__filesystem__list_directory"}}]}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        let s = t.summary();
        assert_eq!(s.tool_calls, 4, "MCP calls are tool calls too");
        assert_eq!(s.mcp.len(), 2, "Bash is not a server");
        let fs = &s.mcp["filesystem"];
        assert_eq!((fs.calls, fs.errors), (2, 0));
        assert_eq!(fs.last_call, parse_rfc3339_utc("2026-09-03T07:00:05.000Z"));
        let cd = &s.mcp["chrome-devtools"];
        assert_eq!((cd.calls, cd.errors), (1, 1), "the failed result is charged to its server, not to Bash's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_context_growth_under_each_tool_and_resets_at_a_compaction() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-context-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let usage = |read: u64, out: u64| format!(r#"{{"cache_read_input_tokens":{read},"output_tokens":{out}}}"#);
        // System prompt and ask: 10k, all "other".
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:00.000Z","message":{{"role":"user","content":"go"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","message":{{"id":"m1","model":"claude-sonnet-5","content":[{{"type":"tool_use","id":"t1","name":"Read"}},{{"type":"tool_use","id":"t2","name":"mcp__fs__read_text_file"}}],"usage":{}}}}}"#, usage(10_000, 100)).unwrap();
        // The same message on a second line must not be a second response.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:01.500Z","message":{{"id":"m1","model":"claude-sonnet-5","content":[{{"type":"text"}}],"usage":{}}}}}"#, usage(10_000, 100)).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:02.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1"}},{{"type":"tool_result","tool_use_id":"t2"}}]}}}}"#).unwrap();
        // 14_100 = 10_000 + the 100-token reply + 4_000 of results, 2_000 each.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:03.000Z","message":{{"id":"m2","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{{"type":"text"}}],"usage":{}}}}}"#, usage(14_100, 50)).unwrap();
        let mut t = ClaudeTranscript::new(&path).with_prices(pricing::builtin_table());
        t.refresh().unwrap();
        let by_name = |s: &SessionSummary| -> std::collections::HashMap<String, crate::model::ContextSource> {
            s.context.sources().into_iter().map(|c| (c.name.clone(), c)).collect()
        };
        let c = by_name(t.summary());
        assert_eq!(c["Read"].tokens, 2_000);
        assert_eq!((c["fs"].tokens, c["fs"].origin, c["fs"].calls), (2_000, ContextOrigin::Mcp, 1));
        assert_eq!(c["other"].tokens, 10_100);
        // sonnet-5 cache read is $0.20/M: other read twice (10_000 + 10_100),
        // each result once.
        assert!((c["Read"].cost_usd - 2_000.0 * 0.2 / 1e6).abs() < 1e-12, "{}", c["Read"].cost_usd);
        assert!((c["other"].cost_usd - 20_100.0 * 0.2 / 1e6).abs() < 1e-12, "{}", c["other"].cost_usd);
        let prompt_cost = t.summary().cost_breakdown.cache_read;
        let attributed: f64 = c.values().map(|x| x.cost_usd).sum();
        assert!((attributed - prompt_cost).abs() < 1e-12, "sources sum to the prompt-side cost");

        // Compaction: the boundary line, then a response whose whole prompt
        // is the summary. Read and fs stop being charged.
        writeln!(f, r#"{{"type":"system","subtype":"compact_boundary","timestamp":"2026-09-03T07:10:00.000Z","compactMetadata":{{"trigger":"auto","preTokens":14100,"postTokens":3000}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:10:01.000Z","isCompactSummary":true,"message":{{"role":"user","content":"CANARY-SUMMARY-TEXT"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:10:05.000Z","message":{{"id":"m3","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{{"type":"text"}}],"usage":{}}}}}"#, usage(3_000, 10)).unwrap();
        t.refresh().unwrap();
        let c = by_name(t.summary());
        assert_eq!(c["other"].tokens, 13_100);
        assert!((c["Read"].cost_usd - 2_000.0 * 0.2 / 1e6).abs() < 1e-12, "not charged after the compaction");

        // The timeline (RFC-110): a point per response and the boundary as a
        // record with the harness's own sizes; the next prompt is `after`.
        let s = t.summary();
        assert_eq!(s.context.points().iter().map(|p| p.prompt).collect::<Vec<_>>(), vec![10_000, 14_100, 3_000]);
        assert!(s.context.points()[2].at.is_some());
        let comp = s.context.compactions();
        assert_eq!(comp.len(), 1);
        assert_eq!((comp[0].seq, comp[0].before, comp[0].summary, comp[0].after), (2, 14_100, Some(3_000), Some(3_000)));
        assert_eq!(
            (comp[0].trigger, comp[0].detected_by),
            (crate::model::CompactionTrigger::Auto, crate::model::CompactionSource::Harness)
        );
        assert!(comp[0].sources_before.iter().any(|x| x.name == "Read"), "{:?}", comp[0].sources_before);
        assert!(!format!("{s:?}").contains("CANARY-SUMMARY-TEXT"), "the summary text is never kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reconstructs_turns_inferences_and_web_searches() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-turns-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        let usage = r#"{"input_tokens":100,"output_tokens":10,"server_tool_use":{"web_search_requests":2,"web_fetch_requests":5}}"#;
        // Prompt at :00; the reply streams as two lines (:02 thinking, :04 tool_use) of one message.
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:00.000Z","message":{{"role":"user","content":"look it up"}}}}"#)
            .unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:02.000Z","message":{{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"thinking"}}],"usage":{usage}}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:04.000Z","message":{{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"t1","name":"Bash"}}],"usage":{usage}}}}}"#).unwrap();
        // Tool result at :05; final reply at :09 ends the turn.
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:05.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t1"}}]}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:09.000Z","message":{{"id":"m2","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{{"type":"text"}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path).with_prices(pricing::builtin_table());
        t.refresh().unwrap();
        let s = t.summary();
        // Two searches on one message id, counted once despite two lines; fetches are free.
        assert_eq!(s.web_searches, 2);
        // sonnet-5: 100*2 + 10*10 = 300 micro-dollars, plus 2 searches at $10/1000, plus 1*2 + 1*10.
        assert!((s.cost_usd - (0.000300 + 0.02 + 0.000012)).abs() < 1e-9, "{}", s.cost_usd);
        let by_kind = |k: SpanKind| s.spans.iter().filter(|sp| sp.kind == k).cloned().collect::<Vec<_>>();
        let turns = by_kind(SpanKind::Turn);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].duration_ms, Some(9_000), "prompt at :00, reply ended at :09");
        let inf = by_kind(SpanKind::Inference);
        assert_eq!(inf.len(), 2);
        assert_eq!(inf[0].duration_ms, Some(4_000), "prompt at :00, last block of the reply at :04");
        assert_eq!(inf[1].duration_ms, Some(4_000), "tool result at :05, reply at :09");
        assert_eq!(by_kind(SpanKind::Tool)[0].duration_ms, Some(1_000));
        // Spans are in transcript order: turn, inference, tool, inference.
        let kinds: Vec<_> = s.spans.iter().map(|sp| sp.kind).collect();
        assert_eq!(kinds, vec![SpanKind::Turn, SpanKind::Inference, SpanKind::Tool, SpanKind::Inference]);
        // A second prompt starts turn 2 and, since turn 1 already ended, leaves it alone.
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:01:00.000Z","message":{{"role":"user","content":"thanks"}}}}"#).unwrap();
        t.refresh().unwrap();
        let turns = by_kind_of(t.summary(), SpanKind::Turn);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].duration_ms, Some(9_000));
        assert!(turns[1].is_open());
        // The model starts a tool call at :01:05, the user interrupts, and the
        // next prompt comes a day later. Turn 2 ends at the last activity,
        // :01:05, not at the next prompt, and the reply-less inference opened
        // by the interruption line is dropped rather than left open.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:01:05.000Z","message":{{"id":"m3","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"t2","name":"Bash"}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:01:06.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"t2"}}]}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-04T07:00:00.000Z","message":{{"role":"user","content":"next day"}}}}"#)
            .unwrap();
        t.refresh().unwrap();
        let turns = by_kind_of(t.summary(), SpanKind::Turn);
        assert_eq!(turns.len(), 3);
        assert_eq!(turns[1].duration_ms, Some(6_000), "turn 2: :01:00 to the interrupted tool result at :01:06");
        assert!(turns[2].is_open());
        let inf = by_kind_of(t.summary(), SpanKind::Inference);
        assert_eq!(inf.iter().filter(|s| s.is_open()).count(), 1, "only the newest inference is open");
        assert_eq!(inf.last().unwrap().started_at, turns[2].started_at);
        // Turn 3 ends at :00:02. Two hours later a slash command writes a meta
        // user line and the model replies with end_turn. That reply is its own
        // inference, and it must not stretch turn 3 or its inference.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-04T07:00:02.000Z","message":{{"id":"m4","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{{"type":"text"}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-04T09:00:00.000Z","isMeta":true,"message":{{"role":"user","content":"<local-command-stdout>"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-04T09:00:03.000Z","message":{{"id":"m5","model":"claude-sonnet-5","stop_reason":"end_turn","content":[{{"type":"text"}}],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        t.refresh().unwrap();
        let turns = by_kind_of(t.summary(), SpanKind::Turn);
        assert_eq!(turns.len(), 3, "a meta line is not a prompt");
        assert_eq!(turns[2].duration_ms, Some(2_000));
        let inf = by_kind_of(t.summary(), SpanKind::Inference);
        let last_two: Vec<_> = inf.iter().rev().take(2).map(|s| s.duration_ms).collect();
        assert_eq!(last_two, vec![Some(3_000), Some(2_000)], "the command's reply is its own 3 s inference");
        // Three days later the harness writes a synthetic notice parented to a
        // meta line. It is not the model and ends nothing.
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-04T09:30:00.000Z","isMeta":true,"message":{{"role":"user","content":"<local-command-stdout>"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-07T09:00:00.000Z","message":{{"id":"synthetic-1","model":"<synthetic>","stop_reason":"stop_sequence","content":[{{"type":"text"}}],"usage":{{"input_tokens":0,"output_tokens":0}}}}}}"#).unwrap();
        t.refresh().unwrap();
        let inf = by_kind_of(t.summary(), SpanKind::Inference);
        assert!(inf.last().unwrap().is_open(), "the meta line's inference has no real reply yet");
        assert_eq!(by_kind_of(t.summary(), SpanKind::Turn)[2].duration_ms, Some(2_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn by_kind_of(s: &SessionSummary, k: SpanKind) -> Vec<crate::model::ToolSpan> {
        s.spans.iter().filter(|sp| sp.kind == k).cloned().collect()
    }

    #[test]
    fn a_fork_s_copy_of_the_message_that_forked_it_is_counted_once() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-fork-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("abc.jsonl");
        // The parent's reply m1 forks a subagent. Its usage: 100 in, 10 out.
        let forking = |side: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-10-23T17:07:54.000Z","sessionId":"abc"{side},"message":{{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_fork","name":"Agent"}}],"usage":{{"input_tokens":100,"output_tokens":10}}}}}}"#
            )
        };
        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-10-23T17:07:50.000Z","sessionId":"abc","message":{{"role":"user","content":[{{"type":"text"}}]}}}}"#).unwrap();
        writeln!(f, "{}", forking("")).unwrap();
        writeln!(f, r#"{{"type":"user","timestamp":"2026-10-23T17:07:55.000Z","sessionId":"abc","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_fork"}}]}}}}"#).unwrap();

        // The fork's transcript opens with the same message, usage and all,
        // then the answer to the forking call with the fork's task beside it.
        let sub = subagents_dir(&path).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("agent-f1.meta.json"), r#"{"agentType":"fork","toolUseId":"toolu_fork"}"#).unwrap();
        let mut g = std::fs::File::create(sub.join("agent-f1.jsonl")).unwrap();
        writeln!(g, r#"{{"type":"fork-context-ref"}}"#).unwrap();
        writeln!(g, "{}", forking(r#","isSidechain":true,"agentId":"f1""#)).unwrap();
        writeln!(g, r#"{{"type":"user","timestamp":"2026-10-23T17:07:55.200Z","sessionId":"abc","isSidechain":true,"agentId":"f1","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_fork"}},{{"type":"text"}}]}}}}"#).unwrap();
        writeln!(g, r#"{{"type":"assistant","timestamp":"2026-10-23T17:08:01.000Z","sessionId":"abc","isSidechain":true,"agentId":"f1","message":{{"id":"s1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_sub","name":"Grep"}}],"usage":{{"input_tokens":1000,"output_tokens":100}}}}}}"#).unwrap();
        writeln!(g, r#"{{"type":"user","timestamp":"2026-10-23T17:08:02.000Z","sessionId":"abc","isSidechain":true,"agentId":"f1","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_sub"}}]}}}}"#).unwrap();

        let mut t = ClaudeTranscript::new(&path).with_prices(pricing::builtin_table());
        t.refresh().unwrap();
        let s = t.summary();
        assert_eq!(s.usage.total(), 110 + 1100, "m1 once, from the parent; s1 from the fork");
        assert_eq!(s.tool_calls, 2, "Agent and Grep; the fork did not call Agent");
        let tools: Vec<_> =
            s.spans.iter().filter(|sp| sp.kind == SpanKind::Tool).map(|sp| (sp.name.as_str(), sp.agent.as_deref())).collect();
        assert_eq!(tools, [("Agent", None), ("Grep", Some("f1"))]);
        let run = &s.subagent_runs[0];
        assert_eq!((run.agent_type.as_deref(), run.tokens, run.tool_calls), (Some("fork"), 1100, 1));
        // The answering line is the fork's prompt: it starts the fork's own
        // turn, which its spans then belong to.
        let turns: Vec<_> = s.spans.iter().filter(|sp| sp.kind == SpanKind::Turn).map(|sp| sp.agent.as_deref()).collect();
        assert_eq!(turns, [None, Some("f1")]);
        // Without the meta file there is no record of which call forked it,
        // and the copy is counted.
        std::fs::remove_file(sub.join("agent-f1.meta.json")).unwrap();
        let mut blind = ClaudeTranscript::new(&path).with_prices(pricing::builtin_table());
        blind.refresh().unwrap();
        assert_eq!(blind.summary().usage.total(), 110 + 110 + 1100);
    }

    #[test]
    fn folds_subagent_transcripts_into_the_parent() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-sub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        // The parent spawns an Agent-tool call at 07:00:00, which is still running.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:00.000Z","sessionId":"abc","cwd":"/tmp/p","message":{{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_agent","name":"Agent"}}],"usage":{{"input_tokens":100,"output_tokens":10}}}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path).with_prices(pricing::builtin_table());
        t.refresh().unwrap();
        assert_eq!(t.summary().usage.total(), 110);
        assert_eq!(t.summary().subagent_turns, 0);
        // sonnet-5: 100*2 + 10*10 = 300 micro-dollars
        assert!((t.summary().cost_usd - 0.000300).abs() < 1e-9);

        // A subagent transcript appears, on a different model, with its own tool call.
        let sub = subagents_dir(&path).unwrap();
        std::fs::create_dir_all(&sub).unwrap();
        let mut g = std::fs::File::create(sub.join("agent-a1.jsonl")).unwrap();
        std::fs::write(
            sub.join("agent-a1.meta.json"),
            r#"{"agentType":"Explore","toolUseId":"toolu_agent","description":"never kept","spawnDepth":1}"#,
        )
        .unwrap();
        writeln!(g, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:01.000Z","sessionId":"abc","isSidechain":true,"agentId":"a1","message":{{"id":"s1","model":"claude-opus-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_sub","name":"Grep"}}],"usage":{{"input_tokens":1000,"output_tokens":100}}}}}}"#).unwrap();
        writeln!(g, r#"{{"type":"user","timestamp":"2026-09-03T07:00:03.000Z","sessionId":"abc","isSidechain":true,"agentId":"a1","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_sub"}}]}}}}"#).unwrap();
        t.refresh().unwrap();
        let s = t.summary();
        assert_eq!(s.usage.total(), 1210);
        assert_eq!(s.turns, 2);
        assert_eq!(s.subagent_turns, 1);
        assert!(s.folds_child_usage, "a child's usage is inside this summary, so the share is worth breaking out");
        assert_eq!(s.tool_calls, 2);
        // opus-5: 1000*5 + 100*25 = 7500 micro-dollars, on top of the parent's 300
        assert!((s.cost_usd - 0.007800).abs() < 1e-9, "{}", s.cost_usd);
        assert_eq!(s.model.as_deref(), Some("claude-sonnet-5"), "the row's model is the parent's");
        assert_eq!(s.session_id.as_deref(), Some("abc"));
        let last = s.last_activity.unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(last % 60, 3, "last activity is the subagent's, which wrote most recently");
        let spans: Vec<_> = s.spans.iter().filter(|sp| sp.kind == SpanKind::Tool).collect();
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].name, "Agent");
        assert!(spans[0].is_open());
        assert_eq!(spans[1].name, "Grep");
        assert!(spans[1].sidechain);
        assert_eq!(spans[1].duration_ms, Some(2_000));
        // Each span names the subagent that issued it, and the run names the
        // call that spawned it: the span with that id, in the parent.
        assert_eq!(spans[0].agent, None);
        assert_eq!(spans[1].agent.as_deref(), Some("a1"));
        assert_eq!(s.subagent_runs.len(), 1);
        let run = &s.subagent_runs[0];
        assert_eq!((run.id.as_str(), run.agent_type.as_deref(), run.spawned_by.as_deref()), ("a1", Some("Explore"), Some("toolu_agent")));
        assert_eq!(run.spawned_by.as_deref(), Some(spans[0].id.as_str()));
        assert_eq!((run.tokens, run.tool_calls, run.model.as_deref()), (1100, 1, Some("claude-opus-5")));
        assert!((run.cost_usd - 0.0075).abs() < 1e-9, "{}", run.cost_usd);
        // The subagent's prompt-less transcript still yields an inference span
        // (its tool result was submitted at 07:00:03 and nothing came back yet).
        let inf: Vec<_> = s.spans.iter().filter(|sp| sp.kind == SpanKind::Inference).collect();
        assert_eq!(inf.len(), 1);
        assert!(inf[0].sidechain);
        assert!(inf[0].is_open());

        // The subagent keeps writing; only the new lines are read.
        writeln!(g, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:04.000Z","sessionId":"abc","isSidechain":true,"agentId":"a1","message":{{"id":"s2","model":"claude-opus-5","stop_reason":"end_turn","content":[],"usage":{{"input_tokens":1,"output_tokens":1}}}}}}"#).unwrap();
        t.refresh().unwrap();
        assert_eq!(t.summary().usage.total(), 1212);
        assert_eq!(t.summary().subagent_turns, 2);
        // The subagent keeps its own context timeline; the parent's has only
        // the parent's response.
        let s = t.summary();
        let prompts: Vec<u64> = s.subagent_runs[0].context_points.iter().map(|p| p.prompt).collect();
        assert_eq!(prompts, [1000, 1]);
        assert_eq!(s.context.points().len(), 1);
        assert_eq!(s.context.points()[0].prompt, 100);
        // 1,000 to 1 halves the prompt: the subagent's own inferred compaction.
        let c = &s.subagent_runs[0].compactions;
        assert_eq!((c.len(), c[0].seq, c[0].detected_by), (1, 1, crate::model::CompactionSource::PromptHalved));
        assert!(s.context.compactions().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_spans_from_tool_use_and_tool_result() {
        let dir = std::env::temp_dir().join(format!("agent-top-claude-spans-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:00.000Z","message":{{"id":"m1","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_a","name":"Bash"}},{{"type":"tool_use","id":"toolu_b","name":"Read"}}],"usage":{{"input_tokens":1}}}}}}"#).unwrap();
        // Results arrive on one line, in the other order, one of them failed.
        writeln!(f, r#"{{"type":"user","timestamp":"2026-09-03T07:00:02.500Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_b","is_error":true}},{{"type":"tool_result","tool_use_id":"toolu_a","is_error":false}}]}},"toolUseResult":{{}}}}"#).unwrap();
        // A subagent call that has not come back yet.
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-09-03T07:00:03.000Z","isSidechain":true,"message":{{"id":"m2","model":"claude-sonnet-5","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"toolu_c","name":"Grep"}}],"usage":{{"input_tokens":1}}}}}}"#).unwrap();
        let mut t = ClaudeTranscript::new(&path);
        t.refresh().unwrap();
        let all = t.summary().spans.to_vec();
        // The tool results at 07:00:02.5 started an inference that the
        // sidechain line at 07:00:03 did not end (it is a different file's
        // business in real life; here it shows the span is still open).
        let inf: Vec<_> = all.iter().filter(|sp| sp.kind == SpanKind::Inference).collect();
        assert_eq!(inf.len(), 1);
        assert_eq!(inf[0].name, "inference");
        assert!(all.iter().all(|sp| sp.kind != SpanKind::Turn), "no prompt line, so no turn");
        let spans: Vec<_> = all.iter().filter(|sp| sp.kind == SpanKind::Tool).cloned().collect();
        assert_eq!(spans.len(), 3);
        assert_eq!(spans[0].name, "Bash");
        assert_eq!(spans[0].duration_ms, Some(2_500));
        assert!(!spans[0].error);
        assert_eq!(spans[1].name, "Read");
        assert_eq!(spans[1].duration_ms, Some(2_500));
        assert!(spans[1].error);
        assert!(spans[2].is_open());
        assert!(spans[2].sidechain);
        assert_eq!(t.summary().tool_calls, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
