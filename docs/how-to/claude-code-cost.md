---
title: "How to see what Claude Code has cost"
description: "See what Claude Code has cost: each session's spend as it runs, and totals by model, project or day from the transcripts on disk. One command, no API key, nothing to set up in Claude Code."
---

# How to see what Claude Code has cost

Run `agent-top report`. It reads the transcripts Claude Code already keeps on disk and prints the tokens and cost of the last 30 days. Nothing needs to be set up in Claude Code, and no API key is needed.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top report --by model
```

## Each session, while it runs

Run `agent-top` with no arguments. The COST column is what each running or recently stopped session has spent so far. Select a session and the detail pane shows its tokens and cost. Recent Claude Code versions also write their own figure when a session exits, and the pane shows it on the line under agent-top's.

## Totals over a week, a month or all time

```sh
agent-top report --since 7d           # the last week
agent-top report --since all          # every transcript on disk
agent-top report --by day             # one row per day
agent-top report --by model           # which model the money went to
agent-top report --by project         # which repository cost the most
agent-top report --json               # the same, for a script
```

![agent-top report since the beginning, by model](../screenshots/report-by-model.png)

## What the figure means

The cost is the token counts in Claude Code's transcripts at Anthropic's list prices, from a table built into agent-top. `agent-top --prices` prints the table, and [Prices](../prices.md) explains how to change a price.

On a Pro or Max subscription nothing is charged per token. The figure is then what the same usage would have cost on the API.

A `+` after a cost means some tokens ran on a model with no known price. The figure is then a floor, and the UNPRICED column says how many tokens are missing from it.

Subagents are counted in their parent session's row.

If agent-top and Claude Code show different totals for a session, [If the cost does not match your harness](../accounting.md#if-the-cost-does-not-match-your-harness) lists the reasons.

## Keeping more than 30 days

Claude Code deletes transcripts older than 30 days by default, and their cost leaves the report with them. `agent-top sync` copies each session into a [local store](../store/index.md) on your machine, and `report` counts the stored sessions after the transcripts are gone. Run it once a day; [Sync](../store/sync.md) shows how to schedule it.

```sh
agent-top sync
agent-top report --since all
```

## Codex, Gemini CLI, OpenCode and Kodelet

The same report covers them. `--by harness`, the default, gives one row per harness and a total across all of them.

Related: [Cost report](../report.md), [Accounting](../accounting.md), [Prices](../prices.md).
