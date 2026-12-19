---
title: "Why is my Claude Code or Codex session slow?"
description: "Find out why a Claude Code, Codex or Gemini CLI session is slow: the time split between tools and the model, a tool call that never returned, the slowest tools, and a prompt that has grown too large."
---

# Why is my Claude Code or Codex session slow?

Open `agent-top`, select the session and press `Tab`. The detail pane switches to the tool trace: every recent tool call and model response on one timeline. It shows whether the time is going to a tool, to the model, or to waiting for you, and whether a tool call is still running.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top
```

![The tool trace: a waterfall of tool calls and model responses for one session](../screenshots/tool-trace.png)

## Reading the trace

```text
 tool trace   5 of 71 calls · window 1m00s
   in tools 58%  model 31%  turn 3m20s…  slowest Bash 20.0s  1 in flight  1 failed
 model            4.2s  ▉▉▉▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏
 Bash             2.5s  ▏▏▏▉▉▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏
 ↳Grep           12.0s  ▏▏▏▏▉▉▉▉▉▉▉▉▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏
 Edit            300ms! ▏▏▏▏▏▏▏▏▏▏▏▏▉▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏
 Bash            20.0s… ▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▏▉▉▉▉▉▉▉▉▉▉▉▉▸
```

- **in tools** and **model** are the share of the window spent in each. The rest is usually the agent waiting for you.
- A row ending in `…` is a tool call that has not returned. A session that looks stuck is often waiting on one, such as a shell command or an MCP server that does not answer.
- A row ending in `!` is a call the harness reported as failed.
- `↳` marks a call made by a subagent.
- **turn** is how long the current turn has been running.

The STATE column says the same at a glance: `running` is mid-turn, `idle` is waiting for you.

## The slowest tools across every agent

Press `l` for the slowest tools, ranked by time with calls, total, average and maximum. Press `f` for the tools that fail most often. Both also run as commands:

```sh
agent-top slow
agent-top fails
```

![The slowest tools leaderboard](../screenshots/slowest-tools.png)

## A prompt that has grown too large

Every model response reads the whole context again, so a long session gets slower and more expensive with each turn. Press `c` for the session's context timeline: the prompt size of every response and every compaction. Press `a` for the advice panel, which names any tool or MCP server whose results are 8k tokens or more per call and have added 40k tokens or more to the prompt.

## Looking at a session that has ended

`agent-top trace` writes a session's tool calls and model turns to a file you can open in [Perfetto](https://ui.perfetto.dev). It works on finished sessions, because the timings come from the transcript.

```sh
agent-top trace --session 9f2c1a4e -o trace.json
```

Related: [The live view](../live-view.md), [Tool trace and export](../trace.md), [Reading the context timeline](../context-timeline.md).
