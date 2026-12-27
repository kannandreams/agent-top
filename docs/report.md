---
description: "agent-top report totals cost and tokens across Claude Code, Codex, Gemini CLI and OpenCode from the transcripts on disk, grouped by harness, model, project or day."
---

# Cost report

The live table is one moment. `agent-top report` reads the transcripts already on disk and totals cost and tokens over a window you choose, grouped by harness, model, project or day. It is the one place that adds Claude, Codex, Gemini and OpenCode into a single figure, priced the same way, so "what has all of this cost me, together" has an answer.

Nothing is written and nothing leaves the machine. It reads the same files the live view does, and a file outside the window is skipped by its modification time without being parsed.

A harness that deletes old transcripts takes their numbers out of the report. When a [local store](store/index.md) exists, the report also counts the sessions in it whose transcripts are gone, and reads a transcript unchanged since the last `agent-top sync` from the store instead of parsing it again. The last line says which it read. The report never writes the store.

```sh
agent-top report                          # the last 30 days, by harness
agent-top report --since 7d               # the last week
agent-top report --since all              # everything on disk
agent-top report --since 2026-09-01       # since a date
agent-top report --by day                 # a spend timeline
agent-top report --by model               # which model cost the most
agent-top report --by project             # which repository cost the most
agent-top report --json                   # the same, structured
agent-top report --no-store               # only the transcripts on disk
agent-top report --db ./mine.db           # a store at another path
agent-top report --energy                 # add the footprint: CO2e, energy and water (experimental)
```

`--energy` adds each group's CO2e as a median with its 90% interval, the change on the period before, and which method estimated it. [Footprint](energy.md) explains the methods.

## Year in review

Run `agent-top recap 2026` to watch the year unfold in your terminal. Leave out the year to use the current UTC year.

The recap reads the same history as the report, including sessions preserved by [sync](store/index.md). It assigns the whole session to its last recorded UTC date, even when the session crossed midnight or New Year. A streak counts consecutive dates with at least one such session. The date range shows the first and last records found. Missing transcripts can leave gaps and shorten streaks. A `+` after the tool count means at least that many calls were recorded.

- Press **Space** to pause or resume, **←** or **→** to change scenes, **r** to replay and **q** to exit. The final summary stays on screen.
- Use `--plain` to skip the animation. This happens automatically in a pipe or a terminal smaller than 64 columns by 22 rows.
- Use `--no-store` for transcripts alone or `--db FILE` to select a different store.
- Use `--demo` for invented sessions. This skips local history entirely.

## By harness

The report below is real, from the machine agent-top is developed on. A cost total gives nothing away, which is why it can be shown where a live screenshot cannot.

![agent-top report since the beginning, by harness: three harnesses, 190 sessions, one total](screenshots/report-by-harness.png)

Each column:

- **SESSIONS** and **TOKENS** are counted from the transcripts.
- **COST** is at list price from the [price table](prices.md). A `+` means some tokens ran on a model with no price, so the figure is a floor, never an estimate.
- **CACHE** is the share of the prompt served from cache. High is efficient. A low number on a long-running model is money left on the table.
- **UNPRICED** is how many tokens the `+` stands for. The footer says what to do about it.

## By project

`--by project` groups by working directory, shown as its last two path components, and turns the report into a rough cost-per-repository view: which of the repos you work in is actually costing the most.

```sh
agent-top report --since all --by project
```

The image below uses invented project names and numbers, not a real machine's, because a real one would publish repository names. Everywhere else on this page the report is real, since a cost total alone gives nothing away; a project breakdown does not, so here it is illustrative only.

![agent-top report by project, with example projects and made-up numbers](screenshots/report-by-project.png)

## By day

`--by day` is a spend timeline: one row per calendar day of last activity, most expensive first.

![agent-top report for the last fourteen days, by day](screenshots/report-by-day.png)

## By model

`--by model` answers which model the money went to. A model with no price shows `$0.00+` and its tokens under UNPRICED rather than a believable small number.

![agent-top report since the beginning, by model](screenshots/report-by-model.png)

## Reconciling with your harness

agent-top and your harness can disagree on a session's cost. Usually the reason is a different price table, a different cache assumption, or a subagent counted in one place and not the other. The worked example in [Where the numbers come from](accounting.md#if-the-cost-does-not-match-your-harness) walks through how to line them up.
