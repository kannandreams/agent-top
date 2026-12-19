---
title: "How to see all your coding agents in one place"
description: "One terminal table of every Claude Code, Codex, Gemini CLI, OpenCode and Kodelet session on your machine: which are working, which are waiting for you, and what each has spent. Nothing to set up in the agents."
---

# How to see all your coding agents in one place

Run `agent-top` in a spare terminal. It shows one row for every Claude Code, Codex, Gemini CLI, OpenCode and Kodelet session on the machine, with whether it is working or waiting for you, its model, tokens and cost. It finds them on its own from the process table and the files each agent writes, so nothing needs to be set up in any of them.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top
```

![agent-top with nine sessions across Claude Code, Codex, Gemini CLI and OpenCode, and the detail pane of the selected one](../screenshots/overview.png)

## What to look at first

- **STATE**: `running` is working on a turn, `idle` is waiting for you, `stopped` has no process left but wrote to its transcript in the last 30 minutes.
- **COST**: what the session has spent so far, at list price.
- **MCP**: how many MCP servers the session started.
- **The header**: totals across every agent, including how many MCP servers are left running with no agent, in red.

Subagents appear with their parent. Claude Code's are counted in the parent's row. Codex and Kodelet subagents get their own rows, nested under the parent.

## Keys

| Key | What it does |
|---|---|
| `j` `k` or arrows | select a session; the detail pane below follows it |
| `s` `r` | sort by another column, reverse the sort |
| `x` | hide stopped sessions |
| `Tab` | switch the detail pane between the process tree and the tool trace |
| `?` | every key |

[Getting started](../getting-started.md) has the full list.

## Keeping it beside your agents

Run it in its own tab or a multiplexer pane next to the agents. Inside tmux, zellij, WezTerm or kitty, `o` on a panel such as the MCP servers list (`m`) opens it in a new pane. [Views and panes](../views-and-panes.md) shows how.

For a one-off look, `agent-top --once` prints the table as text and exits.

## Past sessions

The live view shows sessions running now or stopped in the last 30 minutes. For earlier ones, `agent-top sync` copies every session on disk into a local store, and `agent-top ui` opens a web page of it on your machine, with cost over time and each session's detail.

```sh
agent-top sync && agent-top ui
```

## An agent of your own

An agent you build with an SDK writes no transcript agent-top reads. If it sends OpenTelemetry spans, `agent-top serve --listen` receives them and keeps them with the rest. See [Receive telemetry](../store/telemetry.md).

Related: [The live view](../live-view.md), [Harness support](../harnesses.md).
