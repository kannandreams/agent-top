# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.35.1] - 2026-12-31

### Highlights
A security update for the web server behind `agent-top ui` and `agent-top serve --listen`, and OpenAI's prices as of 2026-12-31. Sessions with GPT-6 models now have a price, and `gpt-5.6-sol` costs more than before, so the totals you see for them will change.

### Security
- `tiny_http`, the web server behind `agent-top ui` and `agent-top serve --listen`, is updated to 0.12.2. It fixes two published weaknesses in how HTTP headers are read and written (RUSTSEC-2026-0729 and RUSTSEC-2026-0730). ([#139](https://github.com/kannandreams/agent-top/pull/139))

### Added
- OpenAI prices for the GPT-6 family, and for the cyber models of GPT-5.5 and GPT-5.6, which were priced as another model. ([#138](https://github.com/kannandreams/agent-top/pull/138))

### Changed
- `gpt-5.6-sol` costs $5 / $30 with $0.50 cached input, up from $4 / $20 with $0.40. Checked 2026-12-31 on OpenAI's pricing page. ([#138](https://github.com/kannandreams/agent-top/pull/138))
- OpenAI charges for cache writes from GPT-5.6 on, and the table has those rates. ([#138](https://github.com/kannandreams/agent-top/pull/138))

## [0.35.0] - 2026-12-27

### Highlights
Run `agent-top recap 2026` in a terminal to see your session calendar, longest streak, busiest date, most-used agents, tokens and tool calls. The recap uses the records still on disk and any sessions saved by `agent-top sync`. It shows the first and last dates found, so you can use it even with partial history.

### Added
- `agent-top recap [YEAR]` defaults to the current UTC year. Each session counts once on the date of its last activity, as in `report --by day`. ([#136](https://github.com/kannandreams/agent-top/pull/136))
- Press Space to pause, the arrow keys to change scenes, `r` to replay and `q` to quit. Use `--plain` for a static summary or `--demo` to try the animation with invented data. ([#136](https://github.com/kannandreams/agent-top/pull/136))

## [0.34.0] - 2026-12-23

### Highlights
`agent-top ui` has a Prompts view under Insights: how many prompts you sent in each project, how long they were, and on which days and at which hours you prompt, in your own time zone. The local store keeps each prompt's size, never its text.

### Added
- `agent-top ui` Insights gains a Prompts view: prompts by project, length, day and weekday hour in your time zone, from a new `prompts` table in the local store that keeps sizes, never text. ([#134](https://github.com/kannandreams/agent-top/pull/134))

### Changed
- The local store moves to schema 9. The first `agent-top sync` after upgrading re-reads every transcript still on disk to add prompt sizes, and older versions of agent-top cannot open the upgraded file. ([#134](https://github.com/kannandreams/agent-top/pull/134))

## [0.33.0] - 2026-12-23

### Highlights
`agent-top prompts` shows how you prompt your agents: how many prompts you sent to Claude Code, Codex and Gemini CLI, in which project, on which day and at what hour, and how long they were. It measures each prompt and keeps only its size.

### Added
- `agent-top prompts` counts the prompts you sent to Claude Code, Codex and Gemini CLI, by project, harness, day or hour, with their lengths, slash commands, shell lines, pastes and images; `--json` too. ([#132](https://github.com/kannandreams/agent-top/pull/132))

## [0.32.3] - 2026-12-19

### Changed
- No change to the binary; the crates.io pages gain a homepage link, keywords and categories, and the docs site gains a How to section. ([#127](https://github.com/kannandreams/agent-top/pull/127), [#129](https://github.com/kannandreams/agent-top/pull/129), [#130](https://github.com/kannandreams/agent-top/pull/130))

## [0.32.2] - 2026-12-09

### Security
- Bump serde_json to 1.0.157 for [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649), [-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650) and [-0659](https://rustsec.org/advisories/RUSTSEC-2026-0659), and move serde and pin-project-lite off yanked versions. ([#124](https://github.com/kannandreams/agent-top/pull/124))

## [0.32.1] - 2026-12-01

### Changed
- Insights, Footprint view: the CO2e card is smaller and sits beside its comparisons (a car, a tree seedling and sea ice, with icons), and energy, water, model time and coverage follow in one row. ([#121](https://github.com/kannandreams/agent-top/pull/121), [#122](https://github.com/kannandreams/agent-top/pull/122))

## [0.32.0] - 2026-11-29

### Highlights
`agent-top ui` has an Insights tab with three views: Cost, Footprint and Context. Context puts every session's context timeline together: how large contexts grow, what fills them, how often they compact, and what re-reading them costs with and without the prompt cache.

Experimental: the footprint needs no setup. agent-top times each response and estimates its CO2e, energy and water from published research, as a median with a 90% interval, with list price as a cross-check. The Footprint view adds the change on the period before, CO2e per unit of work and the footprint by context size.

### Added
- `agent-top ui` replaces the Report tab with Insights, which has three views: Cost (the old report), Footprint and Context. Old `#report` and `#footprint` links still work. ([#118](https://github.com/kannandreams/agent-top/pull/118))
- Insights, Context view: tokens re-read, peak context, what fills it, compactions by day, the cost of re-reading, how fast context fills by model or project, and the heaviest sessions. ([#118](https://github.com/kannandreams/agent-top/pull/118))
- Insights, Footprint view (experimental): CO2e, energy and water with a 90% interval, the change on the period before, the methods compared, CO2e by day, per unit of work and by context size, shares, the heaviest sessions and what is left out. ([#116](https://github.com/kannandreams/agent-top/pull/116), [#118](https://github.com/kannandreams/agent-top/pull/118))
- `agent-top ui` has a project filter beside the range and harness, on every tab. ([#118](https://github.com/kannandreams/agent-top/pull/118))

### Changed
- `agent-top report --energy` estimates every timed or priced session with no setup: response time × server power from published research (Jegham et al. 2025), or list price where there is no timing. `--json` adds a `footprint` object with `{p5, p50, p95}` figures. ([#116](https://github.com/kannandreams/agent-top/pull/116))
- The Cost view's CO2e and energy columns show the median footprint of every row. Models listed in `energy.toml` still use your figures. ([#116](https://github.com/kannandreams/agent-top/pull/116))

## [0.31.0] - 2026-11-28

### Highlights
`agent-top ui` is now a dashboard with Overview, Report, Sessions and Tools tabs. Report groups tokens and cost by harness, model, project or day, sorts by any column and downloads as CSV. It answers where a month of agent spend went without writing SQL.

Experimental: `agent-top report --energy` and the Report tab estimate the CO2e and energy behind your tokens, as a low-to-high range, from coefficients you write and cite in `~/.config/agent-top/energy.toml`. agent-top ships no figures of its own.

### Added
- `agent-top ui` has Overview, Report, Sessions and Tools tabs. Report groups tokens and cost by harness, model, project or day, sorts by any column, and downloads as CSV. ([#110](https://github.com/kannandreams/agent-top/pull/110))
- Experimental: `agent-top report --energy` estimates CO2e and energy from coefficients you write in `~/.config/agent-top/energy.toml`. `--json` gains `output_tokens`, `uncached_prompt_tokens` and an `estimate` per group. `agent-top ui` shows the estimate in its Report tab. ([#112](https://github.com/kannandreams/agent-top/pull/112), [#113](https://github.com/kannandreams/agent-top/pull/113))

### Changed
- `agent-top ui` has a new look and the new agent-top logo: a sidebar, a cost card with daily bars, harness pills, a cost-share column in Report, a filter box and a details cue on Sessions. ([#111](https://github.com/kannandreams/agent-top/pull/111), [#113](https://github.com/kannandreams/agent-top/pull/113))

## [0.30.0] - 2026-11-23

### Highlights
`c` opens a full-width context timeline for the selected agent: the prompt size at every model response, a line at each compaction, and a table giving each compaction's size before, the summary's size, the first prompt after and what had filled the context. It shows how fast a session fills its context and what filled it before each compaction. `agent-top ui` draws the same timeline in a session's detail, from the store.

Each subagent has its own timeline, reached with `Tab` in the view or the Agent list in `agent-top ui`. When the harness records the model's context window (Codex, Kodelet), the timeline draws it and the detail pane gives the context as a share of it. Compactions are exact where the harness records them (Claude Code, OpenCode) and marked as inferred where the prompt fell by half.

### Added
- `c` opens the selected agent's context timeline: prompt size per response, a line at each compaction, and a table of them; `s` splits it by source. ([#97](https://github.com/kannandreams/agent-top/pull/97))
- Each subagent has its own context timeline: `Tab` in the `c` view and an Agent list in `agent-top ui` switch to it. Claude Code, OpenCode and Gemini CLI. ([#99](https://github.com/kannandreams/agent-top/pull/99), [#102](https://github.com/kannandreams/agent-top/pull/102))
- `agent-top ui`: a session's detail draws its context timeline, with each compaction and what filled the context before it; the totals count compactions. ([#98](https://github.com/kannandreams/agent-top/pull/98))
- Codex and Kodelet: the timeline draws the model's context window as the harness reports it, and the detail pane gives the context as a share of it. ([#101](https://github.com/kannandreams/agent-top/pull/101), [#102](https://github.com/kannandreams/agent-top/pull/102))
- Kodelet: the detail pane shows the context's current size, the only context figure Kodelet records. ([#102](https://github.com/kannandreams/agent-top/pull/102))
- `--once` lists every compaction. `--json` agents and subagent runs carry `compactions`, and agents carry `context_window` and `context_now`. ([#97](https://github.com/kannandreams/agent-top/pull/97), [#99](https://github.com/kannandreams/agent-top/pull/99), [#101](https://github.com/kannandreams/agent-top/pull/101), [#102](https://github.com/kannandreams/agent-top/pull/102))
- The store keeps each agent's timeline in `context_points`, `compactions` and `compaction_sources`, with a `compactions_by_day` view, and `sessions` gains `context_window` and `context_now`. The first `sync` after upgrading re-reads every transcript still on disk. ([#98](https://github.com/kannandreams/agent-top/pull/98), [#101](https://github.com/kannandreams/agent-top/pull/101), [#102](https://github.com/kannandreams/agent-top/pull/102))

### Changed
- `agent-top ui`: a session's detail opens in a panel beside the sessions table, which marks the open row, and a run graph opens on its first subagent's spans. `Esc` closes it. ([#95](https://github.com/kannandreams/agent-top/pull/95))
- `agent-top ui`: the sessions table shows how many subagents a session ran, and a session without any says it has no run graph. ([#96](https://github.com/kannandreams/agent-top/pull/96))
- Gemini CLI: a subagent's spans name it, in the run graph and in `agent-top trace`. ([#102](https://github.com/kannandreams/agent-top/pull/102))
- `agent-top-core`: `Agent` gains `context_points`, `compactions`, `context_window` and `context_now`; `SubagentRun` gains `context_points`, `compactions` and `Default`; `ContextLedger` gains `points()`, `compactions()`, `response_at` and `compacted_at`. Code that builds an `Agent` by literal adds four fields. ([#97](https://github.com/kannandreams/agent-top/pull/97), [#99](https://github.com/kannandreams/agent-top/pull/99), [#101](https://github.com/kannandreams/agent-top/pull/101), [#102](https://github.com/kannandreams/agent-top/pull/102))

## [0.29.0] - 2026-11-19

### Highlights
OpenCode 2.x keeps its sessions in a new store, so a session started after upgrading OpenCode had no row in agent-top. Those sessions now get tokens, cost, tool spans, MCP calls and a run graph, and sessions from before the upgrade read as before.

### Added
- OpenCode 2.x: sessions in the v2 store show tokens, cost, turns, tool spans, MCP calls per server and subagent runs. ([#83](https://github.com/kannandreams/agent-top/pull/83))

## [0.28.0] - 2026-11-19

### Highlights
`agent-top ui` draws a session that used subagents as a run graph: the main agent's turns run down a trunk, and each subagent is a branch from the call that spawned it. Two branches side by side are two subagents running at once. Each branch shows its type, duration and cost, and selecting one shows only that subagent's spans. Claude Code and OpenCode.

### Added
- `agent-top ui`: a session that used subagents gets a run graph, with the main agent's turns as a trunk and each subagent as a branch from the call that spawned it. Claude Code and OpenCode. ([#85](https://github.com/kannandreams/agent-top/pull/85), [#88](https://github.com/kannandreams/agent-top/pull/88))
- The store gains a `subagents` table and a `spans.agent` column, filled for Claude Code and OpenCode. The next `sync` re-reads every transcript still on disk. ([#85](https://github.com/kannandreams/agent-top/pull/85), [#88](https://github.com/kannandreams/agent-top/pull/88))
- `--json`: an agent lists its `subagent_runs` for Claude Code and OpenCode, each with its type, tokens, cost and the span that spawned it. ([#87](https://github.com/kannandreams/agent-top/pull/87), [#88](https://github.com/kannandreams/agent-top/pull/88))

### Changed
- `agent-top-core`: `ToolSpan` gains `agent`, and `SessionSummary` and `Agent` gain `subagent_runs`; in `--json`, a span issued by a Claude Code or OpenCode subagent carries `agent`. ([#85](https://github.com/kannandreams/agent-top/pull/85), [#87](https://github.com/kannandreams/agent-top/pull/87), [#88](https://github.com/kannandreams/agent-top/pull/88))
- Building from source with `cargo install` needs Rust 1.89 or newer. ([#86](https://github.com/kannandreams/agent-top/pull/86))

### Fixed
- Claude Code: a forked subagent's transcript repeats the parent's reply that forked it, and that reply's tokens, cost and tool call were counted twice. ([#87](https://github.com/kannandreams/agent-top/pull/87))
- A span from one of two Claude Code subagents running at once could be filed under the other's turn, in the store and in `agent-top trace`. ([#87](https://github.com/kannandreams/agent-top/pull/87))
- `agent-top trace --format otlp`: a subagent's turns and inferences shared span ids with the main agent's. They now have their own, and an `agent_top.agent` attribute. ([#87](https://github.com/kannandreams/agent-top/pull/87))

### Security
- Bump rusqlite to 0.41, which bundles SQLite 3.54.1, for [RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459), and rustix to 1.1.6 for [RUSTSEC-2026-0486](https://rustsec.org/advisories/RUSTSEC-2026-0486). ([#86](https://github.com/kannandreams/agent-top/pull/86))

## [0.27.2] - 2026-10-28

### Changed
- `agent-top-core`: the OTLP decoders behind `serve --listen` move into `otlp_decode`, behind the new off-by-default `decode` feature. ([#81](https://github.com/kannandreams/agent-top/pull/81))

### Security
- Bump rustls to 0.23.46, rustls-webpki to 0.103.16 and webpki-roots to 1.0.11 for [RUSTSEC-2026-0346](https://rustsec.org/advisories/RUSTSEC-2026-0346), [-0347](https://rustsec.org/advisories/RUSTSEC-2026-0347), [-0348](https://rustsec.org/advisories/RUSTSEC-2026-0348), [-0349](https://rustsec.org/advisories/RUSTSEC-2026-0349), [-0381](https://rustsec.org/advisories/RUSTSEC-2026-0381) and [-0382](https://rustsec.org/advisories/RUSTSEC-2026-0382). ([#82](https://github.com/kannandreams/agent-top/pull/82))

## [0.27.1] - 2026-10-07

### Fixed
- `agent-top ui` no longer prints `null` after the totals when every token is priced. ([#78](https://github.com/kannandreams/agent-top/pull/78))

## [0.27.0] - 2026-10-07

### Highlights
`agent-top ui` opens the local store in a browser on this machine: cost by day stacked by harness, the most expensive projects and models, tool latency, and each session's turns with a waterfall of its tool calls and inferences. It reads the store read-only and loads nothing from other sites.

### Added
- `agent-top ui` serves a read-only web view of the local store on `127.0.0.1:4320`: cost by day, project and model, tool latency, MCP servers, and each session's turns with a span waterfall. ([#76](https://github.com/kannandreams/agent-top/pull/76))

### Changed
- `agent-top-store`: `Reader::query_with` binds parameters to a read-only query. ([#76](https://github.com/kannandreams/agent-top/pull/76))

## [0.26.0] - 2026-10-06

### Highlights
`agent-top serve` keeps the local store current, syncing every minute until stopped. With `--listen`, it also receives OpenTelemetry spans from agents you build and run yourself, including in a container, and keeps them beside the coding-agent sessions, priced from the same table. Prompt and tool content is dropped as the spans are decoded.

### Added
- `agent-top serve --listen <addr>` receives OpenTelemetry spans (OTLP/HTTP, protobuf or JSON) from your own agents and keeps them in the local store, priced from the same table; `report` counts them. ([#74](https://github.com/kannandreams/agent-top/pull/74))
- `agent-top serve` syncs the local store on an interval until stopped, logging a line when a sync stores something. ([#73](https://github.com/kannandreams/agent-top/pull/73))

### Changed
- `agent-top sync` no longer rewrites OpenCode and Kodelet sessions that have not changed. ([#73](https://github.com/kannandreams/agent-top/pull/73))
- `agent-top-store`: `Store::sync_with` syncs sources through a given adapter. ([#73](https://github.com/kannandreams/agent-top/pull/73))
- `agent-top report --json`: `source` gains `received_sessions`. ([#74](https://github.com/kannandreams/agent-top/pull/74))
- `agent-top-core` gains the `otlp` module; `agent-top-store` gains `Store::receive` and `StoredSession::attribution`. ([#74](https://github.com/kannandreams/agent-top/pull/74))

## [0.25.0] - 2026-10-06

### Highlights
`agent-top report` counts the sessions in the local store whose transcripts a harness has deleted, so the all-time total stops shrinking. Transcripts unchanged since the last sync are read from the store, which makes the report several times faster.

### Added
- `agent-top report` counts sessions from the local store whose transcripts were deleted, and says on its last line which it read; `--no-store` reads only the transcripts. `--json` gains `source`. ([#70](https://github.com/kannandreams/agent-top/pull/70))

### Changed
- `agent-top-store`: `Reader::sessions` returns each stored session with its transcript's size, time and agent-top version. ([#70](https://github.com/kannandreams/agent-top/pull/70))

## [0.24.0] - 2026-10-06

### Highlights
`agent-top sql` answers questions about the local store with one SQL statement, read-only. Saved views cover cost by day, harness, model and project, tool latency at p50 and p95, and MCP server errors, and the output is a table, JSON or CSV.

### Added
- `agent-top sql` queries the local store read-only, as a table, `--json` or `--csv`, with views for cost by day, harness, model and project, tool latency and MCP errors. ([#67](https://github.com/kannandreams/agent-top/pull/67))

## [0.23.0] - 2026-10-05

### Highlights
`agent-top sync` keeps sessions, spans and MCP calls in a SQLite file on your machine. Claude Code deletes transcripts after 30 days by default, and `agent-top report` loses their cost with them; synced sessions stay. Any SQLite client can query the file.

### Added
- `agent-top sync` keeps sessions, spans and MCP calls in a local SQLite file, so cost history survives a harness deleting its transcripts. ([#65](https://github.com/kannandreams/agent-top/pull/65))

### Changed
- `agent-top-core`: `HarnessAdapter::stamp` and `SourceStamp` are new, and `project_name` and `parent_turn` are public in `model`. ([#65](https://github.com/kannandreams/agent-top/pull/65))

## [0.22.1] - 2026-10-01

### Fixed
- The detail pane's `harness` cost line fits on one line in a 120-column terminal. ([#63](https://github.com/kannandreams/agent-top/pull/63))

## [0.22.0] - 2026-10-01

### Highlights
The detail pane shows Claude Code's own cost for a session on the line under agent-top's. Claude Code writes that figure when a session exits, so the line says when it was written and marks it when the session has used tokens since.

### Added
- Claude Code: the detail pane shows Claude Code's own running cost under agent-top's, with when it was written; `--json` gains `harness_cost`. ([#61](https://github.com/kannandreams/agent-top/pull/61))

## [0.21.2] - 2026-10-01

### Fixed
- `claude-opus-5-5` is priced at its own $4 / $20 rate, with cache reads at $0.20. It was priced as `claude-opus-5`, which overstated its cost. ([#59](https://github.com/kannandreams/agent-top/pull/59))
- Prices for `claude-sonnet-5-5`, `claude-opus-4-5`, `claude-sonnet-4-5` and the retired Opus 4, Opus 4.1, Sonnet 4 and Haiku 3.5, so older sessions in `agent-top report` are no longer unpriced. ([#59](https://github.com/kannandreams/agent-top/pull/59))

## [0.21.1] - 2026-09-24

### Fixed
- Codex: the rate limit no longer drops to 0% when Codex reports a second quota with no windows. The last reading that had windows stays on screen. ([#55](https://github.com/kannandreams/agent-top/pull/55))

## [0.21.0] - 2026-09-20

### Added
- Kodelet: MCP call counts per server, with errors, read from its `mcp__<server>_<tool>` tool names. ([#52](https://github.com/kannandreams/agent-top/pull/52))

### Changed
- The detail pane's `context` section marks its figures as estimates, which `--once` already did. ([#49](https://github.com/kannandreams/agent-top/pull/49))
- `--json` gains `folds_child_usage`, true for a harness whose child sessions are counted in the parent's totals. ([#49](https://github.com/kannandreams/agent-top/pull/49))

## [0.20.0] - 2026-09-20

### Highlights
Kodelet sessions now appear in the table alongside Claude Code, Codex, Gemini CLI and OpenCode. agent-top reads Kodelet's SQLite store read-only and uses the costs Kodelet recorded itself, and child sessions nest under the parent that started them.

### Added
- Kodelet: sessions in the table, the report and the trace, with tokens and cost from Kodelet's own records and child sessions nested under their parent. ([#47](https://github.com/kannandreams/agent-top/pull/47))
- `TOOLS` shows `≥N` where a harness has compacted its history and the count is a floor; `--json` gains `tool_calls_lower_bound`. ([#47](https://github.com/kannandreams/agent-top/pull/47))
- `--json` gains `cache_write_unsplit` on `usage` and `cost_breakdown`, for cache writes a harness records without a TTL. ([#47](https://github.com/kannandreams/agent-top/pull/47))

### Fixed
- OpenCode and Kodelet rows no longer name agent-top's price table as the source of a cost the harness recorded itself. ([#47](https://github.com/kannandreams/agent-top/pull/47))
- `trace -o` no longer prints the session id in its stderr summary. ([#46](https://github.com/kannandreams/agent-top/pull/46))

## [0.19.1] - 2026-09-19

### Added
- `--theme auto|dark|light` picks Catppuccin Mocha or Latte without asking the terminal; `AGENT_TOP_THEME` sets it for every run. ([#45](https://github.com/kannandreams/agent-top/pull/45))

## [0.19.0] - 2026-09-18

### Highlights
Codex subagents now appear as what they are: sessions inside their parent's process. Each one nests under its parent in the table with its nickname and role, keeps its own tokens and cost, and shares one process tree, so memory is counted once.

Codex code mode is opened up. A session that used to show 28 rows of `exec` now shows the commands and patches that ran inside them, in the trace and in context by source.

### Added
- Codex: subagent sessions nest under their parent in the table and in `--once`, named by nickname and role. `--json` gains `subagent` (`parent_session_id`, `nickname`, `role`) per agent. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- Codex: tools run inside a code-mode `exec` call, such as `exec_command` and `apply_patch`, appear in the trace, the tool-call count and context by source. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- Catppuccin Mocha and Latte themes, chosen from the terminal's background colour. ([#43](https://github.com/kannandreams/agent-top/pull/43))

### Changed
- Codex: a code-mode call's context share is divided between its nested tools by the length of each tool's output. Only the length is taken; no output text is kept. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- A nested agent process is labelled `agent` in the process tree and in `--json`; the `subagent` process kind is gone. Older snapshots still load. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- `agent-top-core`: `ProcKind::Subagent` is removed, `HarnessAdapter::prepare` takes the process map, and `Agent` and `SessionSummary` gain `subagent`. ([#44](https://github.com/kannandreams/agent-top/pull/44))

### Fixed
- Linux: worker threads were counted as child processes, which multiplied an agent's memory and process count and showed threads as subagents. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- Codex: on recent versions, context by source sized each tool result from the wrong response and charged typed messages to tools. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- Codex installed through npm is matched to its transcript by the open rollout file instead of by working directory. ([#44](https://github.com/kannandreams/agent-top/pull/44))
- Codex helper processes such as `codex mcp` and the sandbox are no longer listed as agents. ([#44](https://github.com/kannandreams/agent-top/pull/44))

## [0.18.1] - 2026-09-16

### Security
- Bump rustls to 0.23.45 for [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285). ([#42](https://github.com/kannandreams/agent-top/pull/42))

## [0.18.0] - 2026-09-13

### Added
- OpenCode: MCP call counts per server, matched against the server names in OpenCode's config. ([#36](https://github.com/kannandreams/agent-top/pull/36))
- OpenCode: context by source in the detail pane, `--once` and `--json`. ([#37](https://github.com/kannandreams/agent-top/pull/37))
- Prices for `deepseek-v4-pro` and `deepseek-flash` (also `deepseek-v4-flash`), at DeepSeek's peak list rate. ([#38](https://github.com/kannandreams/agent-top/pull/38))

## [0.17.0] - 2026-09-13

### Highlights
Every panel now comes in four sizes: a popup over the table, the full terminal with `Enter`, its own command such as `agent-top mcp`, or a split pane beside the table with `o` under tmux, zellij, WezTerm or kitty. A panel you want to keep watching no longer has to share the screen with the table.

The new `m` panel lists every MCP server on the machine in one place, with the orphaned MCP processes and the agent each one came from.

### Added
- `Enter` expands a popup to fill the terminal, with scrolling; `Esc` returns to the table. ([#34](https://github.com/kannandreams/agent-top/pull/34))
- `agent-top slow`, `fails`, `advice` and `mcp` start directly on one panel. ([#34](https://github.com/kannandreams/agent-top/pull/34))
- `o` opens the current panel in a split pane under tmux, zellij, WezTerm or kitty. ([#34](https://github.com/kannandreams/agent-top/pull/34))
- `m` opens the MCP servers panel: every server under every agent, plus orphaned MCP processes and where they came from. ([#34](https://github.com/kannandreams/agent-top/pull/34))

### Changed
- The help popup lists the panels, and the footer shows `m mcp`. ([#34](https://github.com/kannandreams/agent-top/pull/34))

## [0.16.0] - 2026-09-11

### Added
- A documentation site with a guide to every panel, the cost report, trace export, replay and prices, plus a blog. ([#8](https://github.com/kannandreams/agent-top/pull/8))

### Fixed
- `q` on the update popup quits agent-top; before, it declined the update. ([32fd1a6](https://github.com/kannandreams/agent-top/commit/32fd1a6))
- The detail pane's `web search` label no longer runs into its value. ([#8](https://github.com/kannandreams/agent-top/pull/8))

## [0.15.2] - 2026-09-07

### Changed
- Shorter wording on the update popup. ([#7](https://github.com/kannandreams/agent-top/pull/7))

## [0.15.1] - 2026-09-07

### Fixed
- Timestamps with a numeric zone offset (`+01:00`, `+0100`) now parse. ([#6](https://github.com/kannandreams/agent-top/pull/6))

## [0.15.0] - 2026-09-07

### Highlights
Advice reads the numbers for you. Press `a` to see what looks wasteful right now: a tool whose large results every later response pays to re-read, an MCP server attached but unused for ten minutes, or one whose memory keeps growing with no calls. Each line gives the numbers behind it; agent-top points and changes nothing.

agent-top can now upgrade itself. When a newer version exists, a popup shows the exact command and runs it on `u`, using the installer that installed agent-top.

### Added
- `a` opens the advice panel: expensive context sources, idle MCP servers and MCP servers whose memory keeps growing. Also in `--once` and in `--json` as `advice`. ([#4](https://github.com/kannandreams/agent-top/pull/4))
- When a newer version exists, a popup offers `u` to upgrade and restart. `n` or `Esc` skips that version. ([#5](https://github.com/kannandreams/agent-top/pull/5))

## [0.14.0] - 2026-09-07

### Highlights
Context by source shows which tools and MCP servers are filling the prompt, and what re-reading them has cost. Every response re-reads the whole conversation, so one large file read or a chatty MCP server is paid for again on every later response until compaction. No harness shows this.

### Added
- Context by source in the detail pane, for Claude Code, Codex and Gemini CLI. ([#3](https://github.com/kannandreams/agent-top/pull/3))
- `CONTEXT BY SOURCE` in `--once`, and `context` in `--json`. ([#3](https://github.com/kannandreams/agent-top/pull/3))

## [0.13.0] - 2026-09-05

### Added
- Burn rate: the header shows spend per hour across all agents, averaged over the last minute. ([e9e74e5](https://github.com/kannandreams/agent-top/commit/e9e74e5))
- A daily update check against crates.io. The footer version badge turns amber when a newer version exists. `AGENT_TOP_NO_UPDATE_CHECK=1` turns the check off. ([eafab41](https://github.com/kannandreams/agent-top/commit/eafab41))

### Changed
- The version badge moved from the header to the footer. ([a2035e5](https://github.com/kannandreams/agent-top/commit/a2035e5))
- The help popup is sized to its content. ([eafab41](https://github.com/kannandreams/agent-top/commit/eafab41))

## [0.12.1] - 2026-09-05

### Changed
- Footer keys are grouped, with `q quit` at the right. `x` appears only when there are stopped sessions to hide. ([f4688f6](https://github.com/kannandreams/agent-top/commit/f4688f6))

## [0.12.0] - 2026-09-05

### Added
- `agent-top --whats-new` prints the changelog shipped with the binary. ([d11ab19](https://github.com/kannandreams/agent-top/commit/d11ab19))
- The header, help popup and `--help` show the running version and the upgrade command. ([d11ab19](https://github.com/kannandreams/agent-top/commit/d11ab19))

## [0.11.0] - 2026-09-05

### Added
- `l` opens the slowest tools panel and `f` opens the failed tool calls panel, both across all agents. ([bd2c199](https://github.com/kannandreams/agent-top/commit/bd2c199))

## [0.10.2] - 2026-09-05

### Changed
- The detail pane lists cost, cache, tokens, turns and tool calls before the cost breakdown. ([0ae8767](https://github.com/kannandreams/agent-top/commit/0ae8767))
- With the detail pane open, the agents table takes only the height its rows need. ([67b886e](https://github.com/kannandreams/agent-top/commit/67b886e))

## [0.10.1] - 2026-09-05

### Changed
- No change to the binary; the README gains a key features section. ([19c3730](https://github.com/kannandreams/agent-top/commit/19c3730))

## [0.10.0] - 2026-09-05

### Added
- Cache efficiency: the detail pane shows the share of the prompt served from cache, and `agent-top report` has a `CACHE` column. ([16a08ef](https://github.com/kannandreams/agent-top/commit/16a08ef))

## [0.9.2] - 2026-09-05

### Changed
- No change to the binary; the README introduction is rewritten. ([e910a45](https://github.com/kannandreams/agent-top/commit/e910a45))

## [0.9.1] - 2026-09-05

### Added
- OpenAI prices for the GPT-5 family, so Codex sessions show a cost. ([3430445](https://github.com/kannandreams/agent-top/commit/3430445))

### Changed
- The README is reorganised, with background moved to [docs/why-this-exists.md](docs/why-this-exists.md) and [docs/accounting.md](docs/accounting.md). ([3430445](https://github.com/kannandreams/agent-top/commit/3430445))

## [0.9.0] - 2026-09-05

### Highlights
`agent-top report` answers "what have my agents cost me" across Claude Code, Codex, Gemini CLI and OpenCode together, priced the same way. It reads the transcripts already on disk, so it covers history from before agent-top was installed, and tokens on a model without a price are shown separately rather than counted as free.

### Added
- `agent-top report` totals cost and tokens from transcripts on disk, grouped with `--by harness|model|project|day` over a `--since` window. Supports `--json`. ([5e8cc24](https://github.com/kannandreams/agent-top/commit/5e8cc24))

## [0.8.0] - 2026-09-05

### Added
- Codex rate limits (5-hour and weekly windows) in the detail pane and in `--json` as `rate_limit`. ([370d1ea](https://github.com/kannandreams/agent-top/commit/370d1ea))
- `--once` lists agents at 75% or more of a rate limit under `RATE LIMITS`. ([370d1ea](https://github.com/kannandreams/agent-top/commit/370d1ea))

## [0.7.1] - 2026-09-05

### Added
- OpenCode: turn and inference spans in the tool trace. ([394bfcd](https://github.com/kannandreams/agent-top/commit/394bfcd))

## [0.7.0] - 2026-09-05

### Highlights
OpenCode is the fourth supported harness. Its sessions get a row with tokens, cost, tool calls and a tool trace, read from OpenCode's own database without writing to it, and the cost is the figure OpenCode computed itself.

### Added
- OpenCode support: tokens, cost, model, tool calls, subagents and tool trace, read from OpenCode's database without writing to it. ([2e2f92c](https://github.com/kannandreams/agent-top/commit/2e2f92c))

## [0.6.0] - 2026-09-05

### Added
- Codex and Gemini CLI: MCP call counts per server. ([5a5facd](https://github.com/kannandreams/agent-top/commit/5a5facd))

## [0.5.0] - 2026-09-05

### Highlights
The detail pane shows each MCP server an agent uses as its own row: its process, how often the agent called it, how many calls failed, and its CPU and memory. When an MCP process outlives its agent, the orphan list now says which agent it was left behind by.

### Added
- Claude Code: the detail pane has one row per MCP server with pid, calls, errors, last call, CPU and memory. Also `MCP SERVERS` in `--once` and `mcp_servers` in `--json`. ([9fa6c4d](https://github.com/kannandreams/agent-top/commit/9fa6c4d))
- Orphaned MCP processes name the agent they were orphaned from, and how long ago. In `--json` as `orphan_origins`. ([9fa6c4d](https://github.com/kannandreams/agent-top/commit/9fa6c4d))
- An `npx` or `uvx` wrapper and the server it starts count as one MCP server. ([9fa6c4d](https://github.com/kannandreams/agent-top/commit/9fa6c4d))

### Fixed
- MCP servers were labelled `tool`, and `--resume` and working-directory attribution never matched, because process command lines were never read. ([9fa6c4d](https://github.com/kannandreams/agent-top/commit/9fa6c4d))
- `--json` snapshots from before 0.2.0 replay again. ([9fa6c4d](https://github.com/kannandreams/agent-top/commit/9fa6c4d))

## [0.4.0] - 2026-09-05

### Highlights
Gemini CLI is the third supported harness, with the same row as Claude Code and Codex: tokens, cost, turns, tool calls and the tool trace. Every harness now plugs in through one adapter interface, so adding the next one does not touch the collector.

### Added
- Gemini CLI support: tokens, cost, turns, tool calls, web searches, tool trace and trace export. ([d47ddc2](https://github.com/kannandreams/agent-top/commit/d47ddc2))
- Prices for Gemini 2.5, 3, 3.1, 3.5, 3.6, 3.7 and 3.8 models. ([d47ddc2](https://github.com/kannandreams/agent-top/commit/d47ddc2))

### Changed
- `agent-top-core`: each harness is a `HarnessAdapter`, and `harness::open_transcript` returns `None` for a harness without one. ([d47ddc2](https://github.com/kannandreams/agent-top/commit/d47ddc2))

## [0.3.5] - 2026-09-04

### Added
- The detail pane breaks cost down by token type with the rate applied, and names the price table used. In `--json` as `cost_breakdown` and `price_source`. ([1fb2578](https://github.com/kannandreams/agent-top/commit/1fb2578))

## [0.3.4] - 2026-09-04

### Fixed
- Codex sessions started after the first day of a month were not found. ([e70bc83](https://github.com/kannandreams/agent-top/commit/e70bc83))
- Two Codex app-servers running at once no longer swap conversations. ([e70bc83](https://github.com/kannandreams/agent-top/commit/e70bc83))
- The header sparkline plots output tokens per second, labelled `out tok/s`. ([e70bc83](https://github.com/kannandreams/agent-top/commit/e70bc83))

## [0.3.3] - 2026-09-04

### Added
- `agent-top trace --endpoint URL` posts an OTLP trace to a collector. ([1c8d4a8](https://github.com/kannandreams/agent-top/commit/1c8d4a8))
- A local Jaeger setup in `examples/jaeger/`. ([1c8d4a8](https://github.com/kannandreams/agent-top/commit/1c8d4a8))
- The detail pane shows the `agent-top trace` command for the selected session. ([1c8d4a8](https://github.com/kannandreams/agent-top/commit/1c8d4a8))

## [0.3.2] - 2026-09-04

### Added
- `agent-top trace --format otlp` writes OpenTelemetry JSON for Jaeger, Tempo or any OTLP collector. ([cc4c1df](https://github.com/kannandreams/agent-top/commit/cc4c1df))

## [0.3.1] - 2026-09-04

### Added
- Claude Code web searches are counted and priced; Codex web searches are counted. ([0ad32d5](https://github.com/kannandreams/agent-top/commit/0ad32d5))
- Turn and inference spans in the waterfall, and `kind` on each span in `--json`. ([0ad32d5](https://github.com/kannandreams/agent-top/commit/0ad32d5))
- Chrome trace export nests tool calls and inferences under turns, with separate tracks for subagents. ([0ad32d5](https://github.com/kannandreams/agent-top/commit/0ad32d5))

### Fixed
- An interrupted turn ends at its last line, not at the next prompt. ([0ad32d5](https://github.com/kannandreams/agent-top/commit/0ad32d5))

## [0.3.0] - 2026-09-04

### Highlights
`agent-top trace` turns a session into a timeline you can open in Perfetto: every tool call as a bar with its real duration, so a slow turn shows exactly which call it was waiting on. It reads the whole transcript, not only the recent calls the live view keeps.

### Added
- `agent-top trace` exports a session's tool calls as a Chrome trace for Perfetto or `chrome://tracing`. ([075d2a5](https://github.com/kannandreams/agent-top/commit/075d2a5))
- `agent-top-core`: `SpanLog::unbounded`, `SpanRetention`, `SessionTracker::refresh_all`, `harness::detect` and `harness::open_transcript`. ([075d2a5](https://github.com/kannandreams/agent-top/commit/075d2a5))

### Fixed
- Claude Code subagent usage (2.1.233 and later) is counted in the parent row. ([dcfd7ae](https://github.com/kannandreams/agent-top/commit/dcfd7ae))

## [0.2.1] - 2026-09-04

### Fixed
- No change to the binary; the release workflow runs the full test suite before publishing. ([d0ac169](https://github.com/kannandreams/agent-top/commit/d0ac169))

## [0.2.0] - 2026-09-03

### Highlights
Drift detection catches a harness update that breaks parsing. A renamed transcript field used to show as 0 tokens and `$0.00`, which looks like good news; a session with model responses but no tokens now shows `?` and names the harness version that changed.

### Added
- Drift detection: a session that shows model responses but no tokens reads `?` and names the harness version, instead of `$0.00`. ([4afbce5](https://github.com/kannandreams/agent-top/commit/4afbce5))
- Shell completions with `--completions <shell>`. ([4afbce5](https://github.com/kannandreams/agent-top/commit/4afbce5))

### Changed
- One row per Codex conversation instead of one per process. ([4afbce5](https://github.com/kannandreams/agent-top/commit/4afbce5))

## [0.1.6] - 2026-09-03

### Changed
- No change to the binary; README corrections on pricing and Codex. ([8e6b6bc](https://github.com/kannandreams/agent-top/commit/8e6b6bc))

## [0.1.5] - 2026-09-03

### Added
- Prices live in `prices.toml`. Override or add models in `~/.config/agent-top/prices.toml` or `$AGENT_TOP_PRICES`. ([17165be](https://github.com/kannandreams/agent-top/commit/17165be))
- `--prices` prints the effective price table. ([17165be](https://github.com/kannandreams/agent-top/commit/17165be))

### Fixed
- A price file that fails to parse is reported on stderr. ([17165be](https://github.com/kannandreams/agent-top/commit/17165be))

## [0.1.4] - 2026-09-03

### Changed
- `agent-top-core`: `SpanLog::iter` is double-ended. ([4fb523c](https://github.com/kannandreams/agent-top/commit/4fb523c))

## [0.1.3] - 2026-09-03

### Changed
- No change to the binary; `agent-top-core` has its own crates.io README, and the install section lists every route. ([1be1657](https://github.com/kannandreams/agent-top/commit/1be1657), [fb68ea3](https://github.com/kannandreams/agent-top/commit/fb68ea3))

## [0.1.2] - 2026-09-03

### Added
- Published on crates.io: `cargo install agent-top` and `cargo binstall agent-top`. ([67392ac](https://github.com/kannandreams/agent-top/commit/67392ac))

### Fixed
- Both crates ship with a README. ([67392ac](https://github.com/kannandreams/agent-top/commit/67392ac))

## [0.1.1] - 2026-09-03

### Added
- `--replay <file>` opens a `--json` snapshot in the interactive UI. ([a355d77](https://github.com/kannandreams/agent-top/commit/a355d77))

### Changed
- Rounded, lighter panel borders. ([4435080](https://github.com/kannandreams/agent-top/commit/4435080))
- Header totals are aligned in columns, and the sort direction moved to the footer. ([4435080](https://github.com/kannandreams/agent-top/commit/4435080))

## [0.1.0] - 2026-09-03

### Highlights
The first release: a `top` for coding agents. One table shows every Claude Code and Codex session on the machine with its CPU, memory, tokens and cost, and a detail pane shows its process tree and a waterfall of its recent tool calls. MCP processes left running with no agent above them are flagged as orphans.

### Added
- Interactive TUI with host CPU and memory, a tokens-per-second sparkline, a sortable agent table and a detail pane.
- Discovers Claude Code, Codex, Gemini CLI, OpenCode, Aider, Copilot CLI and cursor-agent processes, with nested agents shown as subagents.
- Claude Code and Codex: tokens, cost, turns and tool calls from transcripts.
- Tool trace: a waterfall of recent tool calls, toggled with `Tab`.
- Orphaned MCP process detection.
- `--once` and `--json` output.
- Prebuilt binaries for macOS and Linux, and a Homebrew tap.
