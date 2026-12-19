---
title: "How to find MCP servers left running after an agent quits"
description: "Find MCP server processes still running after the coding agent that started them has quit, with their pid, memory and the agent they came from. Works for Claude Code, Codex, Gemini CLI, OpenCode and Kodelet."
---

# How to find MCP servers left running after an agent quits

Run `agent-top mcp`. It lists every MCP server under every coding agent on the machine, then the orphaned ones: MCP server processes with no live agent above them. Each orphan shows its pid, its memory, and which agent it was started by and how long ago that agent went.

```sh
brew install kannandreams/tap/agent-top   # or: cargo binstall agent-top
agent-top mcp
```

![The MCP servers popup: servers under each agent, then the orphaned processes](../screenshots/mcp-peek.png)

## Why a server is left running

A coding agent starts a stdio MCP server as a child process and talks to it through pipes. When the agent exits, the pipes close and the server should exit too. A server stays alive when the agent does not close its pipes, which happens with some subagents, or when the server does not exit on end of input. Each session or subagent can leave one more, so memory use grows over days.

## Where agent-top shows them

- **The header** of the live view (`agent-top`) has an `orphaned` count in red.
- **The detail pane** lists them under **orphaned mcp processes**.
- **`agent-top mcp`**, or `m` in the live view, lists every server and every orphan on the machine.
- **`agent-top --once`** prints them as plain text and exits, for a cron job or a script.

![The detail pane: a stopped session, its MCP server, and two orphaned servers in red](../screenshots/stopped-and-orphans.png)

## Stopping one

agent-top never signals a process. Take the pid from the list and stop it yourself:

```sh
kill 6120
```

If the same server keeps coming back, report it with the pid and parent agent that agent-top shows. A harness that does not close its servers is a bug for the harness's issue tracker. A server that ignores the end of its input is a bug for the server's repository.

## Catching it before the agent quits

Press `a` in the live view for the advice panel. It names an MCP server that is attached to a live agent, has answered no calls for ten minutes or more, and whose memory keeps climbing. That is how a leak looks before the agent goes.

Related: [The MCP server that outlives its agent](../blog/posts/the-server-that-outlives-its-agent.md), [The live view](../live-view.md), [Views and panes](../views-and-panes.md).
