---
title: "How to see how much of your Codex usage limit is left"
description: "See how much of your Codex 5-hour and weekly usage limits is used and when each resets, next to each session's tokens and cost, read from the files Codex already writes."
---

# How to see how much of your Codex usage limit is left

Run `agent-top` and select a Codex session. The detail pane has a **rate limit** section: your ChatGPT plan, then one line for each usage window, usually the 5-hour one and the weekly one, with how much is used and when it resets.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top
```

![The detail pane of a Codex session, with a rate limit section: 5h at 62% used, weekly at 81%](../screenshots/codex-detail.png)

## Where the numbers come from

After every model response, Codex writes your account's usage into the session file under `~/.codex/sessions`. The figures are OpenAI's, sent with each response. They are the same numbers Codex's `/status` command shows inside one session. agent-top shows them for every Codex session at once, next to its tokens and cost.

## Reading the section

- **5h** and **weekly** are the two windows. Each shows the share used and the time to its reset.
- The line turns amber at 75% and red at 90%.
- **LIMIT REACHED** in the heading means a limit has been hit. A turn that is already running is allowed to finish.

The limit belongs to your ChatGPT account, so every Codex session reports the same one. The session that responded most recently has the current figure. A session idle since the morning shows the morning's.

## A warning in a script

`agent-top --once` prints a **RATE LIMITS** section listing every live session at 75% or more of either window:

```text
RATE LIMITS (near or at limit)
  codex:payments            81% of its weekly window
```

Stopped sessions are left out, because their window has probably reset since they last ran.

## When there is no rate limit section

- The session uses an API key. It is billed per token and has no plan allowance.
- The harness is another one. Codex is the only harness that writes a usage limit to disk.

For tokens and cost across Codex and every other harness, see [How to see what Claude Code has cost](claude-code-cost.md). The same `agent-top report` covers Codex.

Related: [Codex rate limits, read from the rollout file](../blog/posts/codex-rate-limits.md), [The live view](../live-view.md).
