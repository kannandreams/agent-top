//! Per-harness transcript readers.
//!
//! Each harness writes a different append-only log. A `SessionTracker` turns
//! one of those logs into the harness-neutral `SessionSummary` incrementally.

pub mod claude;
pub mod codex;
pub mod gemini;
pub mod kodelet;
pub mod opencode;

use crate::model::{
    Activity, Attribution, Compaction, CompactionSource, CompactionTrigger, ContextOrigin, ContextPoint, ContextSource, CostBreakdown,
    Harness, ProcNode, SpanKind, TokenUsage, ToolSpan,
};
use crate::process::RawProc;
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Evidence that the parser still understands the file it is reading.
///
/// Every field is read with a fallback to zero, which is the right behaviour
/// for a genuinely absent field and the wrong behaviour for a renamed one: a
/// harness that renames `usage` next week would show a user 0 tokens and $0.00
/// with no error at all. So count the usage records seen and how many of them
/// yielded nothing. Records present and all of them empty is not a quiet
/// session, it is a parser that has fallen behind the format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParseHealth {
    /// Model responses seen. Each of these should account for some tokens.
    pub billable_messages: u64,
    /// Usage records found on them. Zero of these, with messages present, means
    /// the record itself moved or was renamed.
    pub usage_records: u64,
    /// Records found but yielding nothing, which is what a renamed field inside
    /// an intact record looks like.
    pub empty_usage_records: u64,
}

impl ParseHealth {
    /// Enough responses to accuse the parser rather than the session. A couple
    /// of odd messages must not raise the alarm.
    const MIN_EVIDENCE: u64 = 3;

    /// The session did work that must have cost tokens, and we read none.
    ///
    /// Covers both ways a format change reaches us: the usage record moving or
    /// being renamed, so we never find one, and the fields inside it being
    /// renamed, so we find records that read as empty. Neither raises an error
    /// on its own, because every field falls back to zero.
    pub fn fields_unrecognised(&self) -> bool {
        self.billable_messages >= Self::MIN_EVIDENCE && self.usage_records == self.empty_usage_records
    }
}

#[derive(Debug, Clone, Default)]
pub struct SessionSummary {
    pub harness: Option<Harness>,
    pub session_id: Option<String>,
    /// Logical subagent metadata from the transcript, never from process ancestry.
    pub subagent: Option<crate::model::SubagentInfo>,
    pub cwd: Option<PathBuf>,
    pub model: Option<String>,
    pub harness_version: Option<String>,
    pub usage: TokenUsage,
    pub cost_usd: f64,
    /// `cost_usd` by kind of token. See `Agent::cost_breakdown`.
    pub cost_breakdown: CostBreakdown,
    /// Set when the harness records its own costs instead of using our table.
    pub price_source: Option<crate::model::PriceSource>,
    pub unpriced_tokens: u64,
    pub turns: u64,
    pub subagent_turns: u64,
    /// Child sessions are counted in this row's own totals, so the subagent
    /// share of them is worth breaking out. A harness that gives each child a
    /// row of its own leaves this false: nothing was folded in to separate.
    pub folds_child_usage: bool,
    pub tool_calls: u64,
    /// Earlier calls may have been removed from the harness's retained history.
    pub tool_calls_lower_bound: bool,
    /// See `Agent::web_searches`.
    pub web_searches: u64,
    pub spans: SpanLog,
    /// The subagent runs folded into this summary, oldest first. Empty for a
    /// harness that gives each child a session of its own.
    pub subagent_runs: Vec<crate::model::SubagentRun>,
    /// Calls to each MCP server, by the server's name.
    pub mcp: BTreeMap<String, McpUsage>,
    /// What each tool's results added to the prompt, and what carrying it
    /// has cost. See `ContextLedger`.
    pub context: ContextLedger,
    pub health: ParseHealth,
    pub activity: Activity,
    pub started_at: Option<SystemTime>,
    pub last_activity: Option<SystemTime>,
    /// How close the session is to its rate limit, when the harness writes it.
    pub rate_limit: Option<crate::model::RateLimit>,
    /// The harness's own cost figure, when it writes one. See `HarnessCost`.
    pub harness_cost: Option<crate::model::HarnessCost>,
    /// See `Agent::context_window`.
    pub context_window: Option<u64>,
    /// See `Agent::context_now`.
    pub context_now: Option<u64>,
    /// Each prompt the person sent in this session, oldest first: its size
    /// and kind, never its text. A subagent's task is not a prompt.
    pub prompts: Vec<PromptStat>,
}

/// What a person sent the agent, as one prompt: a typed message, a slash
/// command, or a shell line run through the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PromptKind {
    Typed,
    Command,
    Shell,
}

impl PromptKind {
    pub fn label(self) -> &'static str {
        match self {
            PromptKind::Typed => "typed",
            PromptKind::Command => "command",
            PromptKind::Shell => "shell",
        }
    }
}

/// The size of one prompt. The text is read to measure it and then dropped:
/// nothing here can bring it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptStat {
    pub at: Option<SystemTime>,
    pub kind: PromptKind,
    /// Unicode characters, so a prompt in any script counts the same way.
    pub chars: u32,
    /// Runs of non-whitespace.
    pub words: u32,
    pub lines: u32,
    /// Images attached to the prompt.
    pub images: u32,
    /// Whether the prompt holds pasted text the harness marked as pasted.
    pub pasted: bool,
}

impl PromptStat {
    pub fn measure(at: Option<SystemTime>, kind: PromptKind, text: &str, images: usize) -> PromptStat {
        let text = text.trim();
        let clamp = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        PromptStat {
            at,
            kind,
            chars: clamp(text.chars().count()),
            words: clamp(text.split_whitespace().count()),
            lines: if text.is_empty() { 0 } else { clamp(text.lines().count()) },
            images: clamp(images),
            pasted: text.contains("<pasted_content"),
        }
    }
}

/// What a transcript says about one MCP server: how often it was called,
/// how often that failed, and when it was last called.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct McpUsage {
    pub calls: u64,
    pub errors: u64,
    pub last_call: Option<SystemTime>,
}

impl McpUsage {
    pub fn add(&mut self, o: &McpUsage) {
        self.calls += o.calls;
        self.errors += o.errors;
        self.last_call = self.last_call.max(o.last_call);
    }
}

/// What each source has added to a session's context, and what carrying it
/// has cost. Built incrementally by an adapter from two facts it already
/// has: the tool results it sees submitted, and the usage on each response.
///
/// The arithmetic. A response's prompt is the previous response's prompt
/// plus everything appended since: the previous reply, and the tool results
/// that answered it. So `prompt_n - prompt_n-1` is the new material, the
/// previous reply's `output` is the part of it the model wrote itself, and
/// the rest is the tool results submitted in between. Those tokens go to
/// the tools that produced them, split evenly across result records. Each
/// record may split its share by nested tools' byte weights, a heuristic. The
/// first response's whole prompt, the replies, and any growth with no
/// result to explain it (the user's own messages) are `Other`.
///
/// Every response then re-reads the whole context, so each source's live
/// tokens are charged at that response's prompt rate: its prompt-side cost
/// over its prompt tokens, which is mostly the cache-read price with some
/// fresh input mixed in. The first read is charged the same way, so the
/// sources' costs sum to the session's prompt-side cost.
///
/// A compaction replaces the context. The live set is cleared when the
/// harness says one happened (`compacted`), and, for a harness that does
/// not say, when the prompt halves, which nothing else does. Thinking
/// blocks a harness drops between turns shrink the prompt by less than
/// that; the shrink is taken off `Other`, whose replies they were.
#[derive(Debug, Clone, Default)]
pub struct ContextLedger {
    shares: BTreeMap<ContextKey, ContextShare>,
    /// Tokens each source has in the context now; cleared at a compaction.
    live: BTreeMap<ContextKey, u64>,
    /// Results submitted since the last response, by call id, awaiting the
    /// response that will say how big they were.
    pending: Vec<(String, ContextWeights)>,
    /// The last response's prompt and output, for the next delta.
    prev: Option<(u64, u64)>,
    /// The context at every response, oldest first (RFC-110 D1). Not merged
    /// by `merge`: a subagent's context is its own.
    points: Vec<ContextPoint>,
    /// Every compaction, oldest first (RFC-110 D2).
    compactions: Vec<Compaction>,
    /// The last compaction still waits for the response that says how big
    /// the context was after it.
    awaiting_after: bool,
}

/// How many sources a compaction keeps from the context it cleared.
const SOURCES_KEPT: usize = 10;

type ContextKey = (ContextOrigin, String);

/// Per-call byte weights within one result record, not across records.
pub(super) type ContextWeights = Vec<(ContextOrigin, String, u64)>;

/// One source's running totals.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ContextShare {
    pub calls: u64,
    pub tokens: u64,
    pub cost_usd: f64,
}

impl ContextLedger {
    /// The name every non-tool share is filed under.
    pub const OTHER: &str = "other";

    fn other() -> ContextKey {
        (ContextOrigin::Other, Self::OTHER.to_string())
    }

    /// A tool result was submitted to the model. `id` is the harness's call
    /// id, so a harness that names the MCP server only after the result is
    /// written can `retag` it before the response arrives.
    pub fn result(&mut self, id: &str, origin: ContextOrigin, name: &str) {
        self.result_weighted(id, vec![(origin, name.to_string(), 1)]);
    }

    /// Split one result's share by weight; all-zero weights split equally.
    /// Callers resolve missing weights. Empty groups are ignored.
    pub(super) fn result_weighted(&mut self, id: &str, sources: ContextWeights) {
        if !sources.is_empty() {
            self.pending.push((id.to_string(), sources));
        }
    }

    /// Re-file a pending result under another source. A no-op once the
    /// response that sized it has been seen.
    pub fn retag(&mut self, id: &str, origin: ContextOrigin, name: &str) {
        if let Some((_, sources)) = self.pending.iter_mut().find(|(i, _)| i == id) {
            for (source_origin, source_name, _) in sources {
                *source_origin = origin;
                *source_name = name.to_string();
            }
        }
    }

    /// A response came back. Sizes and files whatever was submitted since
    /// the last one, then charges everything in the context for this read.
    /// A record with no prompt is not an API response and is ignored.
    pub fn response(&mut self, usage: &TokenUsage, cost: &CostBreakdown) {
        self.response_at(usage, cost, None);
    }

    /// `response`, for a harness that says when the response was written.
    pub fn response_at(&mut self, usage: &TokenUsage, cost: &CostBreakdown, at: Option<SystemTime>) {
        let prompt = usage.prompt();
        if prompt == 0 {
            return;
        }
        let pending = std::mem::take(&mut self.pending);
        match self.prev {
            Some((p, _)) if prompt < p / 2 => {
                // Compacted: what is in the context now is all new.
                self.record_compaction(at, CompactionTrigger::Unknown, CompactionSource::PromptHalved, p, None);
                self.live.clear();
                self.file(prompt, 0, pending);
            }
            Some((p, o)) if prompt >= p => {
                let growth = prompt - p;
                let reply = o.min(growth);
                self.file(growth - reply, reply, pending);
            }
            Some(_) => {
                // Shrunk, but not compacted: thinking blocks dropped between
                // turns. They were part of a reply, so the shrink is Other's.
                let e = self.live.entry(Self::other()).or_default();
                *e = e.saturating_sub(self.prev.map(|(p, _)| p - prompt).unwrap_or(0));
                self.file(0, 0, pending);
            }
            None => self.file(prompt, 0, pending),
        }
        let prompt_cost = cost.input + cost.cache_read + cost.cache_write_5m + cost.cache_write_1h;
        if prompt_cost > 0.0 {
            let rate = prompt_cost / prompt as f64;
            for (k, t) in &self.live {
                self.shares.entry(k.clone()).or_default().cost_usd += *t as f64 * rate;
            }
        }
        self.prev = Some((prompt, usage.output));
        if std::mem::take(&mut self.awaiting_after)
            && let Some(c) = self.compactions.last_mut()
        {
            c.after = Some(prompt);
        }
        let mut point = ContextPoint { at, prompt, output: usage.output, cache_read: usage.cache_read, ..Default::default() };
        for ((origin, _), t) in &self.live {
            match origin {
                ContextOrigin::Tool => point.tool += t,
                ContextOrigin::Mcp => point.mcp += t,
                ContextOrigin::Other => point.other += t,
            }
        }
        self.points.push(point);
    }

    /// Note a compaction before the live set is cleared, with the sources
    /// that filled it. `after` is filled by the next response.
    fn record_compaction(
        &mut self,
        at: Option<SystemTime>,
        trigger: CompactionTrigger,
        detected_by: CompactionSource,
        before: u64,
        summary: Option<u64>,
    ) {
        let mut sources: Vec<ContextSource> = self
            .live
            .iter()
            .filter(|(_, t)| **t > 0)
            .map(|((origin, name), t)| ContextSource { name: name.clone(), origin: *origin, calls: 0, tokens: *t, cost_usd: 0.0 })
            .collect();
        sources.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
        sources.truncate(SOURCES_KEPT);
        self.compactions.push(Compaction {
            at,
            seq: self.points.len(),
            trigger,
            detected_by,
            before,
            summary,
            after: None,
            sources_before: sources,
        });
        self.awaiting_after = true;
    }

    /// Split evenly across records, then by weight within each record.
    /// No pending result puts everything under `Other`.
    fn file(&mut self, results: u64, other: u64, pending: Vec<(String, ContextWeights)>) {
        if pending.is_empty() {
            self.add(Self::other(), results + other, 0);
            return;
        }
        self.add(Self::other(), other, 0);
        let n = pending.len() as u64;
        let (each, mut rem) = (results / n, results % n);
        for (_, sources) in pending {
            let t = each + u64::from(rem > 0);
            rem = rem.saturating_sub(1);
            let total: u128 = sources.iter().map(|(_, _, weight)| u128::from(*weight)).sum();
            let denominator = if total == 0 { sources.len() as u128 } else { total };
            let mut remaining = t;
            let mut parts: Vec<_> = sources
                .into_iter()
                .map(|(origin, name, weight)| {
                    let weight = if total == 0 { 1 } else { u128::from(weight) };
                    let numerator = u128::from(t) * weight;
                    let tokens = (numerator / denominator) as u64;
                    remaining -= tokens;
                    ((origin, name), tokens, numerator % denominator)
                })
                .collect();
            // Largest remainders first; stable ties follow contribution order.
            parts.sort_by_key(|part| std::cmp::Reverse(part.2));
            for (key, tokens, _) in parts {
                let tokens = tokens + u64::from(remaining > 0);
                remaining = remaining.saturating_sub(1);
                self.add(key, tokens, 1);
            }
        }
    }

    fn add(&mut self, key: ContextKey, tokens: u64, calls: u64) {
        if tokens == 0 && calls == 0 {
            return;
        }
        let sh = self.shares.entry(key.clone()).or_default();
        sh.tokens += tokens;
        sh.calls += calls;
        *self.live.entry(key).or_default() += tokens;
    }

    /// The harness replaced the context with a summary. Whatever the next
    /// response carries is new.
    pub fn compacted(&mut self) {
        self.compacted_at(None, CompactionTrigger::Unknown, None, None);
    }

    /// `compacted`, with what the harness recorded about it. `before` falls
    /// back to the last prompt when the harness gives no size.
    pub fn compacted_at(&mut self, at: Option<SystemTime>, trigger: CompactionTrigger, before: Option<u64>, summary: Option<u64>) {
        let before = before.or(self.prev.map(|(p, _)| p)).unwrap_or(0);
        self.record_compaction(at, trigger, CompactionSource::Harness, before, summary);
        self.live.clear();
        self.prev = None;
    }

    /// The context at every response this ledger was fed, oldest first.
    pub fn points(&self) -> &[ContextPoint] {
        &self.points
    }

    /// Every compaction this ledger saw, oldest first.
    pub fn compactions(&self) -> &[Compaction] {
        &self.compactions
    }

    /// Fold another ledger's totals in, as a parent folds its subagents.
    /// The running state is not merged: a fold is read, never fed.
    pub fn merge(&mut self, other: &ContextLedger) {
        for (k, sh) in &other.shares {
            let e = self.shares.entry(k.clone()).or_default();
            e.calls += sh.calls;
            e.tokens += sh.tokens;
            e.cost_usd += sh.cost_usd;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.shares.is_empty()
    }

    /// Every source, largest first.
    pub fn sources(&self) -> Vec<ContextSource> {
        let mut v: Vec<ContextSource> = self
            .shares
            .iter()
            .map(|((origin, name), sh)| ContextSource {
                name: name.clone(),
                origin: *origin,
                calls: sh.calls,
                tokens: sh.tokens,
                cost_usd: sh.cost_usd,
            })
            .collect();
        v.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.name.cmp(&b.name)));
        v
    }
}

/// The server behind an MCP tool name. Claude Code names them
/// `mcp__<server>__<tool>`; the server part may itself contain underscores,
/// so the split is on the first double underscore after the prefix and the
/// tool part is whatever follows the last one.
pub fn mcp_server_of(tool_name: &str) -> Option<&str> {
    let rest = tool_name.strip_prefix("mcp__")?;
    let server = match rest.rfind("__") {
        Some(i) => &rest[..i],
        None => rest,
    };
    if server.is_empty() { None } else { Some(server) }
}

/// Spans kept per session by the live tracker. A screenful of waterfall is
/// a few dozen rows; the rest is history nobody scrolls to in a live view, and
/// every span costs a clone on each refresh. An export wants the whole session
/// and uses `SpanLog::unbounded` in a separate pass; see `SpanRetention`.
///
/// Sized for roughly a hundred tool calls: each model response also adds an
/// inference span and each human prompt a turn span.
pub const MAX_SPANS: usize = 256;

/// A bounded, in-order log of tool spans, built by pairing a harness's
/// "call started" and "call finished" records by call id.
///
/// Records arrive interleaved and out of order (agents run tools in parallel),
/// so a span is closed by searching back for the still-open span with that id
/// rather than assuming the most recent one.
#[derive(Debug, Clone)]
pub struct SpanLog {
    spans: VecDeque<ToolSpan>,
    cap: usize,
    /// Stamped on every span opened while it is set. See `set_agent`.
    agent: Option<String>,
}

impl Default for SpanLog {
    fn default() -> Self {
        SpanLog { spans: VecDeque::new(), cap: MAX_SPANS, agent: None }
    }
}

impl SpanLog {
    /// A log that keeps every span. For a one-shot pass over a whole
    /// transcript, never for the live tracker, where the memory and the clone
    /// per refresh would grow with the session.
    pub fn unbounded() -> Self {
        SpanLog { spans: VecDeque::new(), cap: usize::MAX, agent: None }
    }

    /// Name the subagent whose line is being read, or `None` for the main
    /// agent. Every span opened until the next call carries it in
    /// `ToolSpan::agent`. A parser calls this once per line, so a transcript
    /// that interleaves several subagents tags each span with its own.
    pub fn set_agent(&mut self, agent: Option<&str>) {
        if self.agent.as_deref() != agent {
            self.agent = agent.map(str::to_string);
        }
    }

    /// Record the start of a tool call. Ignored when that id is already open,
    /// so a transcript line replayed by the harness does not double-count.
    pub fn open(&mut self, id: String, name: String, at: SystemTime, sidechain: bool) {
        self.open_kind(id, name, at, sidechain, SpanKind::Tool);
    }

    /// `open`, for any kind of span.
    pub fn open_kind(&mut self, id: String, name: String, at: SystemTime, sidechain: bool, kind: SpanKind) {
        if id.is_empty() || self.spans.iter().any(|s| s.is_open() && s.id == id) {
            return;
        }
        if self.spans.len() >= self.cap {
            self.spans.pop_front();
        }
        let agent = self.agent.clone();
        self.spans.push_back(ToolSpan { id, name, started_at: at, duration_ms: None, sidechain, error: false, kind, agent });
    }

    /// Move the end of the newest span with this id to `at`, open or not. An
    /// inference span grows as the response streams in, one content block
    /// per line, and its end is wherever the last block landed.
    pub fn end_at(&mut self, id: &str, at: SystemTime) {
        let Some(s) = self.spans.iter_mut().rev().find(|s| s.id == id) else { return };
        s.duration_ms = Some(at.duration_since(s.started_at).map(|d| d.as_millis() as u64).unwrap_or(0));
    }

    /// The newest open span of this kind, if any.
    pub fn open_of_kind(&self, kind: SpanKind) -> Option<&ToolSpan> {
        self.spans.iter().rev().find(|s| s.is_open() && s.kind == kind)
    }

    /// Remove the newest span with this id if it is still open. For a span
    /// that turned out not to be one: an inference that never produced a
    /// reply because the user interrupted or submitted again.
    pub fn discard_open(&mut self, id: &str) {
        if let Some(i) = self.spans.iter().rposition(|s| s.is_open() && s.id == id) {
            self.spans.remove(i);
        }
    }

    /// Close the open call with this id. A result whose call scrolled out of
    /// the window, or that we never saw start, is dropped.
    pub fn close(&mut self, id: &str, at: SystemTime, error: bool) {
        let Some(s) = self.spans.iter_mut().rev().find(|s| s.is_open() && s.id == id) else { return };
        s.duration_ms = Some(at.duration_since(s.started_at).map(|d| d.as_millis() as u64).unwrap_or(0));
        s.error = error;
    }

    pub fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Oldest first. Double-ended so callers can take the newest spans without
    /// collecting the whole log first, which the UI and the golden tests both do.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &ToolSpan> + ExactSizeIterator {
        self.spans.iter()
    }

    pub fn to_vec(&self) -> Vec<ToolSpan> {
        self.spans.iter().cloned().collect()
    }

    /// One log from several, ordered by start time, keeping the newest `cap`.
    /// A parent's spans and its subagents' spans interleave in wall-clock
    /// order, which is what a waterfall wants.
    pub fn merged<'a>(logs: impl IntoIterator<Item = &'a SpanLog>, cap: usize) -> SpanLog {
        let mut spans: Vec<ToolSpan> = logs.into_iter().flat_map(|l| l.spans.iter().cloned()).collect();
        spans.sort_by_key(|s| s.started_at);
        if spans.len() > cap {
            spans.drain(..spans.len() - cap);
        }
        SpanLog { spans: spans.into(), cap, agent: None }
    }

    pub fn cap(&self) -> usize {
        self.cap
    }
}

/// How many of a session's tool spans a tracker keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpanRetention {
    /// The newest `MAX_SPANS`, enough for the live waterfall. The default.
    #[default]
    Recent,
    /// Every span in the transcript, for a trace export. Memory grows with
    /// the session, so this is for a single pass, not a tracker kept across
    /// refreshes.
    All,
}

impl SpanRetention {
    pub(crate) fn log(self) -> SpanLog {
        match self {
            SpanRetention::Recent => SpanLog::default(),
            SpanRetention::All => SpanLog::unbounded(),
        }
    }
}

pub trait SessionTracker {
    /// Ingest whatever was appended since the last call. Returns true when
    /// there is still unread data (the byte budget was exhausted).
    fn refresh(&mut self) -> anyhow::Result<bool>;
    fn summary(&self) -> &SessionSummary;
    fn path(&self) -> &Path;

    /// Ingest the whole file, however many refreshes that takes. For a
    /// one-shot read such as an export; the live collector spreads a large
    /// transcript over several ticks instead.
    fn refresh_all(&mut self) -> anyhow::Result<()> {
        while self.refresh()? {}
        Ok(())
    }
}

/// What a harness's own registry says about one of its processes, when it
/// keeps one (Claude Code's `~/.claude/sessions/<pid>.json`). Every field is
/// optional; a harness with no registry returns none of this.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RegistryHints {
    pub name: Option<String>,
    pub session_id: Option<String>,
    pub cwd: Option<PathBuf>,
    pub version: Option<String>,
    /// The harness's own word for its state (`busy`, `idle`, ...), which beats
    /// any transcript heuristic.
    pub status: Option<String>,
}

/// What the collector knows about a process when it asks an adapter which
/// transcript is the process's.
pub struct AttributeContext<'a> {
    pub cwd: Option<&'a Path>,
    pub proc_start: SystemTime,
    pub now: SystemTime,
    /// Transcripts already given to another process this pass. An adapter
    /// must not hand one out twice.
    pub attached: &'a HashSet<PathBuf>,
    /// A transcript idle for longer than this is a finished conversation, not
    /// a thread of a process that cannot otherwise be matched.
    pub activity_timeout: Duration,
}

/// One harness, as the collector sees it: where its transcripts are, which
/// belongs to which process, and how to read one. The collector holds a list
/// of these and never names a harness itself, so adding a harness is one
/// module and one line in `adapters()`. Process recognition stays in
/// `process::classify_agent`, which also knows the harnesses that have no
/// transcript adapter yet.
pub trait HarnessAdapter {
    fn harness(&self) -> Harness;

    /// Re-list the transcripts written since `since`. Called every
    /// `fs_scan_interval`, not every tick.
    fn rescan(&mut self, since: SystemTime);

    /// Called once per pass with this harness's root processes, before any
    /// of them is attributed. For work that must see every process at once:
    /// Codex reads which rollouts each process holds open here, so that no
    /// process's fallback can claim a thread another is demonstrably writing.
    fn prepare(&mut self, _roots: &[&ProcNode], _by_pid: &std::collections::HashMap<u32, &RawProc>) {}

    /// The harness's own registry entry for a process, if it keeps one.
    fn hints(&self, _pid: u32) -> Option<RegistryHints> {
        None
    }

    /// The transcripts this process is writing, newest activity first, and
    /// how sure the adapter is. One per conversation: a Codex app-server hosts
    /// many, a CLI runs one, a process with none gets an empty list.
    fn attribute(&self, root: &ProcNode, raw: Option<&RawProc>, ctx: &AttributeContext) -> (Vec<PathBuf>, Attribution);

    /// Recently written transcripts no process owns: the stopped list.
    fn unowned(&self, attached: &HashSet<PathBuf>) -> Vec<PathBuf>;

    /// A tracker for one transcript.
    fn open(&self, path: &Path, spans: SpanRetention) -> Box<dyn SessionTracker>;

    /// Whether this harness wrote the file, judged from its first few lines.
    fn detect(&self, path: &Path) -> bool;

    /// Every transcript on disk, however old, with the id a user would type
    /// to name it. For `agent-top trace --session <id>`.
    fn transcripts(&self) -> Vec<(String, PathBuf)>;

    /// The size and modification time of everything `open` reads for this
    /// transcript, so the store can skip one that has not changed since it
    /// was synced. `None` when the transcript is not a file (a database row),
    /// which is always re-read.
    fn stamp(&self, path: &Path) -> Option<SourceStamp> {
        SourceStamp::of_file(path)
    }
}

/// What `HarnessAdapter::stamp` compares: total bytes and the newest
/// modification time, in milliseconds since the epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceStamp {
    pub size: u64,
    pub mtime_ms: i64,
}

impl SourceStamp {
    pub fn of_file(path: &Path) -> Option<SourceStamp> {
        let md = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        let mtime_ms = md.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis() as i64;
        Some(SourceStamp { size: md.len(), mtime_ms })
    }

    /// Both files' bytes, and the later of their times.
    pub fn with(self, other: SourceStamp) -> SourceStamp {
        SourceStamp { size: self.size + other.size, mtime_ms: self.mtime_ms.max(other.mtime_ms) }
    }
}

/// Every harness that has a transcript adapter, in the order they are asked.
/// The order matters to `detect` alone: Gemini's metadata line carries a
/// `sessionId` like Claude Code's lines do, so it is asked first.
pub fn adapters() -> Vec<Box<dyn HarnessAdapter>> {
    vec![
        Box::new(codex::CodexAdapter::default()),
        Box::new(gemini::GeminiAdapter::default()),
        Box::new(opencode::OpenCodeAdapter::default()),
        Box::new(kodelet::KodeletAdapter::default()),
        Box::new(claude::ClaudeAdapter::default()),
    ]
}

/// The adapter for one harness, or none when it has only a process table entry.
pub fn adapter_for(harness: Harness) -> Option<Box<dyn HarnessAdapter>> {
    adapters().into_iter().find(|a| a.harness() == harness)
}

/// Which harness wrote a transcript, judged from its first few lines. Anything
/// no adapter recognises is not a transcript agent-top reads.
pub fn detect(path: &Path) -> Option<Harness> {
    adapters().iter().find(|a| a.detect(path)).map(|a| a.harness())
}

/// A tracker for a transcript whose harness is already known, or none when
/// that harness has no transcript adapter.
pub fn open_transcript(path: &Path, harness: Harness, spans: SpanRetention) -> Option<Box<dyn SessionTracker>> {
    adapter_for(harness).map(|a| a.open(path, spans))
}

/// The first few lines of a file, parsed, for `HarnessAdapter::detect`.
pub(crate) fn head_lines(path: &Path) -> Vec<serde_json::Value> {
    use std::io::{BufRead, BufReader};
    let Ok(f) = std::fs::File::open(path) else { return Vec::new() };
    BufReader::new(f).lines().map_while(Result::ok).take(5).filter_map(|l| serde_json::from_str(&l).ok()).collect()
}

/// Bytes ingested per tracker per refresh. Keeps a cold start on a 100 MB
/// transcript from freezing the first frame; the rest streams in on later ticks.
pub const REFRESH_BUDGET_BYTES: usize = 8 * 1024 * 1024;

/// Parse an RFC 3339 timestamp like `2026-09-03T07:15:34.123Z` into SystemTime
/// without pulling in a date crate. The UTC `Z` form is what Claude Code,
/// Codex and Gemini write; a numeric offset (`+01:00`, `-0700`) is accepted
/// too, since a harness that writes local time would otherwise lose its
/// last-activity time and with it the idle clock and the mtime fallbacks.
pub fn parse_rfc3339_utc(s: &str) -> Option<SystemTime> {
    let s = s.trim();
    // Split off the zone: `Z`, or a signed offset after the time.
    let (s, offset_secs) = match s.strip_suffix(['Z', 'z']) {
        Some(rest) => (rest, 0i64),
        None => {
            let t_pos = s.find('T')?;
            let sign_pos = s[t_pos..].rfind(['+', '-'])? + t_pos;
            let (rest, zone) = s.split_at(sign_pos);
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let digits: String = zone[1..].chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() != 4 {
                return None;
            }
            let oh = digits[..2].parse::<i64>().ok()?;
            let om = digits[2..].parse::<i64>().ok()?;
            (rest, sign * (oh * 3600 + om * 60))
        }
    };
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-');
    let (y, mo, da) = (d.next()?.parse::<i64>().ok()?, d.next()?.parse::<u32>().ok()?, d.next()?.parse::<u32>().ok()?);
    let mut t = time.split(':');
    let (h, mi) = (t.next()?.parse::<u64>().ok()?, t.next()?.parse::<u64>().ok()?);
    let sec_str = t.next()?;
    let (sec, frac) = match sec_str.split_once('.') {
        Some((s, f)) => (s.parse::<u64>().ok()?, f),
        None => (sec_str.parse::<u64>().ok()?, ""),
    };
    let nanos: u32 = if frac.is_empty() {
        0
    } else {
        let mut f = frac.to_string();
        f.truncate(9);
        while f.len() < 9 {
            f.push('0');
        }
        f.parse().ok()?
    };
    let days = days_from_civil(y, mo, da);
    // Local time minus its offset is UTC.
    let secs = days * 86_400 + (h * 3600 + mi * 60 + sec) as i64 - offset_secs;
    if secs < 0 {
        return None;
    }
    Some(SystemTime::UNIX_EPOCH + std::time::Duration::new(secs as u64, nanos))
}

// Howard Hinnant's days-from-civil algorithm.
pub(crate) fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(secs: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
    }

    #[test]
    fn pairs_spans_by_id_out_of_order() {
        let mut log = SpanLog::default();
        log.open("a".into(), "Bash".into(), at(10), false);
        log.open("b".into(), "Read".into(), at(11), true);
        // Replay of the same start line must not open a second span.
        log.open("a".into(), "Bash".into(), at(10), false);
        // Results come back in the other order.
        log.close("b", at(12), false);
        log.close("a", at(14), true);
        // A result with no matching call is ignored.
        log.close("zzz", at(15), false);
        let v = log.to_vec();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "Bash");
        assert_eq!(v[0].duration_ms, Some(4_000));
        assert!(v[0].error);
        assert_eq!(v[1].duration_ms, Some(1_000));
        assert!(v[1].sidechain);
        assert!(!v[1].error);
    }

    #[test]
    fn keeps_the_newest_spans_and_reports_open_ones() {
        let mut log = SpanLog::default();
        for i in 0..(MAX_SPANS + 10) {
            log.open(format!("id{i}"), "T".into(), at(i as u64), false);
            log.close(&format!("id{i}"), at(i as u64), false);
        }
        assert_eq!(log.len(), MAX_SPANS);
        assert_eq!(log.iter().next().unwrap().id, "id10");
        log.open("live".into(), "Bash".into(), at(500), false);
        let last = log.to_vec().pop().unwrap();
        assert!(last.is_open());
        assert_eq!(last.elapsed_ms(at(503)), 3_000);
    }

    #[test]
    fn end_at_moves_the_end_of_any_kind_of_span() {
        let mut log = SpanLog::default();
        log.open_kind("inference:1".into(), "inference".into(), at(10), false, SpanKind::Inference);
        assert!(log.open_of_kind(SpanKind::Inference).is_some());
        assert!(log.open_of_kind(SpanKind::Turn).is_none());
        // The response streams in over three lines; the span ends at the last one.
        log.end_at("inference:1", at(11));
        log.end_at("inference:1", at(13));
        log.end_at("nope", at(99));
        let v = log.to_vec();
        assert_eq!(v[0].duration_ms, Some(3_000));
        assert_eq!(v[0].kind, SpanKind::Inference);
        assert!(log.open_of_kind(SpanKind::Inference).is_none());
        // Discarding only removes open spans; the ended one stays.
        log.discard_open("inference:1");
        assert_eq!(log.len(), 1);
        log.open_kind("inference:2".into(), "inference".into(), at(20), false, SpanKind::Inference);
        log.discard_open("inference:2");
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn unbounded_log_keeps_everything() {
        let mut log = SpanLog::unbounded();
        for i in 0..(MAX_SPANS * 3) {
            log.open(format!("id{i}"), "T".into(), at(i as u64), false);
            log.close(&format!("id{i}"), at(i as u64 + 1), false);
        }
        assert_eq!(log.len(), MAX_SPANS * 3);
        assert_eq!(log.iter().next().unwrap().id, "id0");
        assert_eq!(SpanRetention::default(), SpanRetention::Recent);
    }

    #[test]
    fn detects_the_harness_from_the_first_lines() {
        let dir = std::env::temp_dir().join(format!("agent-top-detect-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let codex = dir.join("rollout.jsonl");
        std::fs::write(&codex, "{\"type\":\"session_meta\",\"payload\":{\"id\":\"x\"}}\n").unwrap();
        let claude = dir.join("s.jsonl");
        // A summary line first, as Claude Code writes on resume, then a real one.
        std::fs::write(&claude, "{\"type\":\"summary\",\"leafUuid\":\"u\"}\n{\"type\":\"user\",\"sessionId\":\"abc\"}\n").unwrap();
        let other = dir.join("other.jsonl");
        std::fs::write(&other, "{\"hello\":1}\nnot json\n").unwrap();
        assert_eq!(detect(&codex), Some(Harness::Codex));
        assert_eq!(detect(&claude), Some(Harness::Claude));
        assert_eq!(detect(&other), None);
        assert_eq!(detect(&dir.join("missing.jsonl")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_the_server_behind_an_mcp_tool() {
        assert_eq!(mcp_server_of("mcp__filesystem__read_file"), Some("filesystem"));
        assert_eq!(mcp_server_of("mcp__chrome-devtools__take_screenshot"), Some("chrome-devtools"));
        assert_eq!(mcp_server_of("mcp__claude_ai_Gmail__authenticate"), Some("claude_ai_Gmail"));
        assert_eq!(mcp_server_of("mcp__odd"), Some("odd"));
        assert_eq!(mcp_server_of("mcp____x"), None);
        assert_eq!(mcp_server_of("Bash"), None);
    }

    #[test]
    fn accuses_the_parser_only_with_enough_evidence() {
        // Healthy: records found on the messages, tokens read from them.
        let h = ParseHealth { billable_messages: 40, usage_records: 40, empty_usage_records: 0 };
        assert!(!h.fields_unrecognised());
        // One odd message among many is a message, not a format change.
        let h = ParseHealth { billable_messages: 40, usage_records: 40, empty_usage_records: 39 };
        assert!(!h.fields_unrecognised());
        // Fields inside the record renamed: records found, all of them empty.
        let h = ParseHealth { billable_messages: 40, usage_records: 40, empty_usage_records: 40 };
        assert!(h.fields_unrecognised());
        // The record itself renamed or moved: messages, but no records at all.
        // This is the case a naive check misses, because there is nothing to count.
        let h = ParseHealth { billable_messages: 40, usage_records: 0, empty_usage_records: 0 };
        assert!(h.fields_unrecognised());
        // Too early to tell: a session that has barely started.
        let h = ParseHealth { billable_messages: 2, usage_records: 0, empty_usage_records: 0 };
        assert!(!h.fields_unrecognised());
        // Nothing parsed at all is silence, not evidence.
        assert!(!ParseHealth::default().fields_unrecognised());
    }

    fn usage(prompt: u64, output: u64) -> TokenUsage {
        TokenUsage { cache_read: prompt, output, ..Default::default() }
    }

    /// $1 per million prompt tokens, so a source's cost is its live tokens
    /// summed over the responses that read them, in micro-dollars.
    fn cost(prompt: u64) -> CostBreakdown {
        CostBreakdown { cache_read: prompt as f64 / 1e6, ..Default::default() }
    }

    fn share<'a>(v: &'a [ContextSource], name: &str) -> &'a ContextSource {
        v.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no source {name}"))
    }

    #[test]
    fn context_ledger_files_prompt_growth_under_the_results_that_caused_it() {
        let mut l = ContextLedger::default();
        // First response: the whole prompt is the system prompt and the ask.
        l.response(&usage(1_000, 100), &cost(1_000));
        // Two tool results, then a response 2_300 bigger: 100 of that is the
        // reply, 2_200 the results, split evenly.
        l.result("a", ContextOrigin::Tool, "Read");
        l.result("b", ContextOrigin::Mcp, "fs");
        l.response(&usage(3_300, 50), &cost(3_300));
        let v = l.sources();
        assert_eq!(share(&v, "Read").tokens, 1_100);
        assert_eq!(share(&v, "fs").tokens, 1_100);
        assert_eq!(share(&v, "fs").origin, ContextOrigin::Mcp);
        assert_eq!(share(&v, "fs").calls, 1);
        let other = share(&v, ContextLedger::OTHER);
        assert_eq!((other.tokens, other.calls), (1_100, 0));
        // Costs: Other was read twice (1_000 then 1_100), the results once.
        assert!((other.cost_usd - 2_100e-6).abs() < 1e-12, "{}", other.cost_usd);
        assert!((share(&v, "Read").cost_usd - 1_100e-6).abs() < 1e-12);
        // The sources sum to the prompt-side cost.
        let total: f64 = v.iter().map(|s| s.cost_usd).sum();
        assert!((total - 4_300e-6).abs() < 1e-12, "{total}");
        assert_eq!(v[0].tokens, 1_100, "largest first");
    }

    #[test]
    fn context_ledger_weights_preserve_equal_shares_between_result_records() {
        let mut l = ContextLedger::default();
        l.response(&usage(1_000, 100), &cost(1_000));
        l.result_weighted("wrapper", vec![(ContextOrigin::Tool, "exec_command".into(), 1), (ContextOrigin::Tool, "apply_patch".into(), 3)]);
        l.result("direct", ContextOrigin::Mcp, "fs");
        l.response(&usage(3_100, 0), &cost(3_100));
        let v = l.sources();
        assert_eq!(share(&v, "exec_command").tokens, 250);
        assert_eq!(share(&v, "apply_patch").tokens, 750);
        assert_eq!(share(&v, "fs").tokens, 1_000);
        assert_eq!(v.iter().map(|s| s.calls).sum::<u64>(), 3);
        assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), 3_100);
        assert!((v.iter().map(|s| s.cost_usd).sum::<f64>() - 4_100e-6).abs() < 1e-12);
    }

    #[test]
    fn context_ledger_weighted_rounding_handles_zero_and_equal_weights() {
        for (weights, tokens, expected) in [
            ([0, 0, 0], 2, [1, 1, 0]),
            ([1, 1, 1], 2, [1, 1, 0]), // Caller-resolved missing weights.
            ([0, 1, 3], 1, [0, 0, 1]),
            ([0, 1, 3], 2, [0, 1, 1]),
            ([0, 1, 3], 0, [0, 0, 0]),
        ] {
            let mut l = ContextLedger::default();
            l.response(&usage(100, 0), &cost(100));
            l.result_weighted("wrapper", weights.into_iter().enumerate().map(|(i, w)| (ContextOrigin::Tool, i.to_string(), w)).collect());
            l.response(&usage(100 + tokens, 0), &cost(100 + tokens));
            let v = l.sources();
            for (i, tokens) in expected.into_iter().enumerate() {
                let source = share(&v, &i.to_string());
                assert_eq!((source.calls, source.tokens), (1, tokens), "weights: {weights:?}");
            }
            assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), 100 + tokens);
            assert!((v.iter().map(|s| s.cost_usd).sum::<f64>() - (200 + tokens) as f64 / 1e6).abs() < 1e-12);
        }
    }

    #[test]
    fn context_ledger_weighted_empty_groups_do_not_lose_tokens() {
        let mut l = ContextLedger::default();
        l.result_weighted("empty", Vec::new());
        l.response(&usage(100, 0), &cost(100));
        assert_eq!(share(&l.sources(), ContextLedger::OTHER).tokens, 100);
        l.result_weighted("empty", Vec::new());
        l.result("direct", ContextOrigin::Tool, "Read");
        l.response(&usage(200, 0), &cost(200));
        let v = l.sources();
        assert_eq!((share(&v, "Read").calls, share(&v, "Read").tokens), (1, 100));
        assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), 200);
    }

    #[test]
    fn context_ledger_weights_aggregate_repeated_names_and_survive_retagging() {
        let mut l = ContextLedger::default();
        l.response(&usage(100, 0), &cost(100));
        let sources = vec![(ContextOrigin::Tool, "Read".into(), 1), (ContextOrigin::Tool, "Read".into(), 3)];
        l.result_weighted("first", sources.clone());
        l.response(&usage(140, 0), &cost(140));
        assert_eq!((share(&l.sources(), "Read").calls, share(&l.sources(), "Read").tokens), (2, 40));
        l.result_weighted("second", sources);
        l.retag("second", ContextOrigin::Mcp, "fs");
        assert_eq!(l.pending[0].1, vec![(ContextOrigin::Mcp, "fs".into(), 1), (ContextOrigin::Mcp, "fs".into(), 3)]);
        l.response(&usage(180, 0), &cost(180));
        let v = l.sources();
        assert_eq!((share(&v, "fs").calls, share(&v, "fs").tokens), (2, 40));
        assert_eq!(share(&v, "fs").origin, ContextOrigin::Mcp);
        assert_eq!((share(&v, "Read").calls, share(&v, "Read").tokens), (2, 40));
        assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), 180);
    }

    #[test]
    fn context_ledger_weights_use_wide_products_and_sums() {
        let mut l = ContextLedger::default();
        l.result_weighted("wrapper", vec![(ContextOrigin::Tool, "a".into(), u64::MAX), (ContextOrigin::Tool, "b".into(), u64::MAX - 1)]);
        l.response(&usage(u64::MAX, 0), &cost(u64::MAX));
        let v = l.sources();
        assert_eq!(share(&v, "a").tokens, u64::MAX / 2 + 1);
        assert_eq!(share(&v, "b").tokens, u64::MAX / 2);
        assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), u64::MAX);
        assert_eq!(v.iter().map(|s| s.calls).sum::<u64>(), 2);
    }

    #[test]
    fn context_ledger_weighted_costs_conserve_totals_across_rereads_and_compaction() {
        let mut l = ContextLedger::default();
        l.response(&usage(1_000, 100), &cost(1_000));
        l.result_weighted("wrapper", vec![(ContextOrigin::Tool, "exec_command".into(), 1), (ContextOrigin::Tool, "apply_patch".into(), 3)]);
        l.response(&usage(1_500, 50), &cost(1_500));
        let v = l.sources();
        assert_eq!(share(&v, "exec_command").tokens, 100);
        assert_eq!(share(&v, "apply_patch").tokens, 300);
        l.response(&usage(1_550, 10), &cost(1_550));
        let v = l.sources();
        assert!((share(&v, "exec_command").cost_usd - 200e-6).abs() < 1e-12);
        assert!((share(&v, "apply_patch").cost_usd - 600e-6).abs() < 1e-12);
        assert!((v.iter().map(|s| s.cost_usd).sum::<f64>() - 4_050e-6).abs() < 1e-12);

        l.response(&usage(500, 10), &cost(500)); // Implicit compaction.
        l.response(&usage(510, 0), &cost(510));
        l.compacted();
        l.response(&usage(700, 0), &cost(700));
        let v = l.sources();
        assert!((share(&v, "exec_command").cost_usd - 200e-6).abs() < 1e-12);
        assert!((share(&v, "apply_patch").cost_usd - 600e-6).abs() < 1e-12);
        assert_eq!(v.iter().map(|s| s.calls).sum::<u64>(), 2);
        assert_eq!(v.iter().map(|s| s.tokens).sum::<u64>(), 2_760);
        assert!((v.iter().map(|s| s.cost_usd).sum::<f64>() - 5_760e-6).abs() < 1e-12);
    }

    #[test]
    fn context_ledger_takes_a_shrink_off_other_and_a_halving_as_compaction() {
        let mut l = ContextLedger::default();
        l.response(&usage(10_000, 2_000), &cost(10_000));
        l.result("a", ContextOrigin::Tool, "Bash");
        l.response(&usage(12_500, 3_000), &cost(12_500)); // Bash gets 500
        // Thinking dropped at the new turn: 1_000 smaller. Bash keeps its 500;
        // Other's live share takes the shrink and no source grows.
        l.response(&usage(11_500, 10), &cost(11_500));
        let v = l.sources();
        assert_eq!(share(&v, "Bash").tokens, 500);
        assert_eq!(share(&v, ContextLedger::OTHER).tokens, 12_000);
        // Bash was read by the two responses since it arrived: 500 * 2.
        assert!((share(&v, "Bash").cost_usd - 1_000e-6).abs() < 1e-12);
        // Compaction halves the prompt: the old context is gone, the summary
        // is Other, and Bash is no longer charged.
        l.response(&usage(3_000, 10), &cost(3_000));
        let v = l.sources();
        assert!((share(&v, "Bash").cost_usd - 1_000e-6).abs() < 1e-12, "not charged after compaction");
        assert_eq!(share(&v, ContextLedger::OTHER).tokens, 15_000);
        // A harness that says so resets the same way, mid-growth.
        l.compacted();
        l.response(&usage(4_000, 10), &cost(4_000));
        let v = l.sources();
        assert_eq!(share(&v, ContextLedger::OTHER).tokens, 19_000);
        assert!((share(&v, "Bash").cost_usd - 1_000e-6).abs() < 1e-12);
    }

    #[test]
    fn context_ledger_keeps_a_point_per_response_and_a_record_per_compaction() {
        use crate::model::{CompactionSource, CompactionTrigger};
        let mut l = ContextLedger::default();
        l.response(&usage(10_000, 2_000), &cost(10_000));
        l.result("a", ContextOrigin::Tool, "Bash");
        l.response(&usage(12_500, 10), &cost(12_500)); // the reply is 2_000, Bash 500
        let p = l.points();
        assert_eq!(p.len(), 2);
        assert_eq!((p[1].prompt, p[1].tool, p[1].mcp, p[1].other), (12_500, 500, 0, 12_000), "the split sums to the prompt");

        // The prompt halves: an inferred compaction, sized by the next response.
        l.response(&usage(3_000, 10), &cost(3_000));
        let c = &l.compactions()[0];
        assert_eq!((c.seq, c.before, c.after, c.summary), (2, 12_500, Some(3_000), None));
        assert_eq!((c.detected_by, c.trigger), (CompactionSource::PromptHalved, CompactionTrigger::Unknown));
        let names: Vec<_> = c.sources_before.iter().map(|s| (s.name.as_str(), s.tokens)).collect();
        assert_eq!(names, vec![(ContextLedger::OTHER, 12_000), ("Bash", 500)], "what filled it, largest first");
        assert_eq!(l.points()[2].other, 3_000);

        // The harness says so: its own sizes, and `after` waits for the next response.
        l.compacted_at(None, CompactionTrigger::Manual, Some(9_000), Some(1_000));
        assert_eq!(l.compactions()[1].after, None);
        l.response(&usage(4_000, 10), &cost(4_000));
        let c = &l.compactions()[1];
        assert_eq!((c.seq, c.before, c.summary, c.after), (3, 9_000, Some(1_000), Some(4_000)));
        assert_eq!((c.detected_by, c.trigger), (CompactionSource::Harness, CompactionTrigger::Manual));
        assert_eq!(l.compactions().len(), 2, "a harness compaction is not also counted as a halving");

        // A fold takes totals, never another agent's timeline.
        let mut parent = ContextLedger::default();
        parent.merge(&l);
        assert!(parent.points().is_empty() && parent.compactions().is_empty());
    }

    #[test]
    fn context_ledger_retags_pending_results_and_merges() {
        let mut l = ContextLedger::default();
        l.response(&usage(100, 0), &cost(100));
        l.result("c1", ContextOrigin::Tool, "fetch");
        l.retag("c1", ContextOrigin::Mcp, "apps");
        l.retag("zzz", ContextOrigin::Mcp, "nope");
        // No usage record: not a response, nothing filed.
        l.response(&TokenUsage::default(), &CostBreakdown::default());
        l.response(&usage(300, 0), &cost(300));
        let v = l.sources();
        assert_eq!(v.len(), 2);
        assert_eq!((share(&v, "apps").origin, share(&v, "apps").tokens), (ContextOrigin::Mcp, 200));
        assert!(v.iter().all(|s| s.name != "fetch"));

        let mut sub = ContextLedger::default();
        sub.response(&usage(50, 0), &cost(50));
        sub.result("x", ContextOrigin::Mcp, "apps");
        sub.response(&usage(70, 0), &cost(70));
        l.merge(&sub);
        let v = l.sources();
        assert_eq!(share(&v, "apps").tokens, 220);
        assert_eq!(share(&v, "apps").calls, 2);
        assert_eq!(share(&v, ContextLedger::OTHER).tokens, 150);
        assert!(!l.is_empty() && ContextLedger::default().is_empty());
    }

    #[test]
    fn parses_timestamps() {
        let t = parse_rfc3339_utc("1970-01-02T00:00:00.000Z").unwrap();
        assert_eq!(t, SystemTime::UNIX_EPOCH + Duration::from_secs(86_400));
        let t = parse_rfc3339_utc("2026-09-03T07:15:34.5Z").unwrap();
        let secs = t.duration_since(SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(secs.as_secs(), 1_788_419_734);
        assert_eq!(secs.subsec_millis(), 500);
        assert!(parse_rfc3339_utc("nope").is_none());
    }
}

#[cfg(test)]
mod rfc3339_tests {
    use super::parse_rfc3339_utc;
    use std::time::{Duration, UNIX_EPOCH};

    fn secs(s: &str) -> u64 {
        parse_rfc3339_utc(s).unwrap().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }

    /// Debt #5: the same instant written with an offset parses to the same
    /// time as its `Z` form, and the fraction and the sign survive.
    #[test]
    fn offsets_are_folded_into_utc() {
        let z = secs("2026-09-03T07:15:34Z");
        assert_eq!(secs("2026-09-03T08:15:34+01:00"), z);
        assert_eq!(secs("2026-09-03T00:15:34-07:00"), z);
        assert_eq!(secs("2026-09-03T08:15:34+0100"), z, "no colon");
        assert_eq!(secs("2026-09-03T07:15:34+00:00"), z);
        assert_eq!(secs("2026-09-03T12:45:34+05:30"), z, "half-hour zone");
        let ms = parse_rfc3339_utc("2026-09-03T08:15:34.250+01:00").unwrap();
        assert_eq!(ms, UNIX_EPOCH + Duration::new(z, 250_000_000));
        // A date's own hyphens are not mistaken for a zone sign.
        assert_eq!(secs("2026-09-03T07:15:34.5Z"), z);
        // Not timestamps.
        assert!(parse_rfc3339_utc("2026-09-03T07:15:34").is_none(), "no zone at all");
        assert!(parse_rfc3339_utc("2026-09-03T07:15:34+1").is_none());
        assert!(parse_rfc3339_utc("garbage").is_none());
    }
}
