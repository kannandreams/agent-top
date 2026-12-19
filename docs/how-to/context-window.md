---
title: "What filled my Claude Code context window?"
description: "See what filled a Claude Code, Codex, Gemini CLI or OpenCode session's context window: the prompt size at every response, each compaction, and how many tokens each tool and MCP server added."
---

# What filled my Claude Code context window?

Run `agent-top`, select the session and look at the **context** section of the detail pane. It lists each tool and MCP server by how many tokens its results added to the prompt, and what re-reading them has cost. Press `c` for the context timeline: the prompt size at every response, and every compaction.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top
```

## What each tool added

The **context** section shows one row per source: each tool, each MCP server, and `prompts & replies` for your messages and the model's answers. **added** is the tokens its results put into the prompt. **cost** is what the session has paid to re-read them, because every response sends the whole context again.

The split per tool is an estimate made from the token counts the harness records. The total is exact. [Accounting](../accounting.md#context-by-source) has the method.

## The timeline

Press `c` on a session. Each point is one model response, and its height is the prompt that response read. The line climbs as the session goes on. A compaction is where the harness summarised the conversation and started again from the summary, so the line drops.

In the timeline, `s` splits the line by source, `Tab` steps to each subagent, and `Esc` closes it. The same chart is in the web view, `agent-top ui`, after `agent-top sync`.

![The context timeline in agent-top ui: the prompt size per response, six compactions, and the compactions table](../screenshots/home-context.png)

## Shapes and what to do

| You see | What you can do |
|---|---|
| Steep steps: one tool result added tens of thousands of tokens | Ask for narrower reads: a line range, `grep`, `head`, a filtered command. |
| Compactions a few responses apart | Start a fresh session for the next task, or split the work across subagents. |
| A high floor after every compaction | Remove MCP servers the session does not use, and trim large memory files. These are sent with every prompt. |
| A long climb close to the limit | Run `/compact` at a good stopping point, so the summary covers a finished step. |

Press `a` for the advice panel. It names any tool or MCP server whose results are 8k tokens or more per call and have added 40k tokens or more to the prompt.

## Which agents

The context section and the timeline work for Claude Code, Codex, OpenCode and Gemini CLI. Kodelet records only its usage so far, so its context section is empty and its timeline has the current size only. Codex and Kodelet also record the model's context window, so their sessions show how full it is, such as `120k now of 258k (46%)`. Claude Code does not record its window.

Related: [Reading the context timeline](../context-timeline.md), [Context compaction in Claude Code and Codex](../blog/posts/context-compaction.md), [Accounting](../accounting.md).
