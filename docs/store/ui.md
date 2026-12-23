---
description: "agent-top ui serves a read-only web view of the local store on this machine: an overview of cost; Insights into cost, footprint and context across sessions; the sessions with their detail; and tool latency."
---

# Web view

`agent-top ui` serves a web page of the [local store](index.md) on this machine.

```sh
agent-top ui                         # http://127.0.0.1:4320/
agent-top ui --addr 127.0.0.1:8080   # another port
agent-top ui --db ./mine.db          # another store
```

Open the address it prints in a browser. To try the page without installing anything, open the [demo](../demo/index.html): the same page, on a made-up store.

![A walk through agent-top ui: switching the range and harness, Insights by model and by day, the Footprint and Context views, then a session's run graph and each subagent's spans](../ui-demo.gif)

![agent-top ui: totals, cost by day stacked by harness, cost by project and by model](../screenshots/ui-overview.png#only-light)
![agent-top ui in dark mode: totals, cost by day stacked by harness, cost by project and by model](../screenshots/ui-overview-dark.png#only-dark)

The page has four tabs: **Overview**, **Insights**, **Sessions** and **Tools**. Insights has four views, **Cost**, **Footprint**, **Context** and **Prompts**, switched under the page title. The range (7, 30 or 90 days, or all), the harness and the project sit at the top and apply to every tab.

![Insights, Cost view, grouped by model: sessions, turns, tool calls, each kind of token, cache hit, cost and unpriced tokens, with a total row](../screenshots/ui-report.png)

| Tab | Section | What it shows |
|---|---|---|
| Overview | Totals | cost, sessions, tokens, cache hit and unpriced tokens for the range, and how many compactions there were |
| Overview | Cost by day | one column per day, stacked by harness; **Table** shows the same numbers as rows |
| Overview | Cost by project, cost by model | the ten most expensive |
| Insights: Cost | Report | one row per harness, model, project or day, the groups `agent-top report` prints: sessions, turns, tool calls, input, cache write, cache read, output, tokens, cache hit, cost and unpriced tokens, with a total row; select a heading to sort, **CSV** to download the rows |
| Insights: Cost | CO2e and energy (experimental) | the median CO2e and energy of each row, from the [footprint](../energy.md); **CSV** adds the 5th and 95th percentiles |
| Insights: Footprint (experimental) | Totals | CO2e as a median with its 90% interval and the change on the period before, energy, water, model time, and the share of tokens estimated |
| Insights: Footprint | CO2e per unit of work | the median per timed response, per hour of model time, per session, per list-price dollar and per million tokens, each against the period before |
| Insights: Footprint | How the methods compare | each method's energy for the period on one logarithmic axis: response time, list price, your table if you have one, and the per-prompt figures for reference |
| Insights: Footprint | CO2e by day | the median as a column and the 90% interval as a whisker; a session counts on the days its responses ran |
| Insights: Footprint | By context size | the response-time footprint by the context each response carried, from under 50k to over 1M tokens |
| Insights: Footprint | Where it comes from, heaviest sessions | shares of the median by model, project or harness, and the ten sessions with the most CO2e, each opening its detail |
| Insights: Footprint | Put another way | kilometres driven, a tree seedling's growth and Arctic sea ice, at the median, when the interval is within 5× |
| Insights: Footprint | Exact, estimated and left out | what is counted, what is assumed and what is not in the figure |
| Insights: Context | Totals | context tokens re-read over every response and the share from the prompt cache, the largest context, compactions by trigger, tokens added per response, and how many sessions have a context timeline |
| Insights: Context | Largest context per session | sessions by their largest context, and how many in each size compacted; with the model's window only where the harness wrote it |
| Insights: Context | What fills the context | the estimated split into tool results, MCP results and prompts and replies, and the tools and MCP servers that held the most before compactions |
| Insights: Context | Compactions by day | automatic, manual and inferred compactions, and the context before and after |
| Insights: Context | Cost of re-reading, main agent and subagents | cache reads at list price against the same tokens read uncached; the share of tokens re-read by subagents |
| Insights: Context | How fast context fills | by model or project: median peak, tokens added per response, responses per compaction and the share read from cache |
| Insights: Context | Heaviest sessions | the ten sessions that re-read the most, each opening its detail and context timeline |
| Insights: Prompts | Totals | typed prompts, the sessions and days they came from, words; the median, average, 90th percentile and longest length in characters; slash commands and shell lines; prompts with pasted text and images; and how many sessions have prompt sizes |
| Insights: Prompts | Prompts by project, prompt length | the ten projects with the most prompts, a project being the last folder of the working directory; typed prompts by length, from under 50 to 5,000 characters and over |
| Insights: Prompts | Prompts by day, when you prompt | typed prompts per day, and every prompt by weekday and hour, in the browser's time zone |
| Insights: Prompts | By project | every project's counts and lengths, the figures [`agent-top prompts`](../prompts.md) prints |
| Tools | Tool latency | calls, errors, p50, p95 and the longest call for each tool |
| Tools | MCP servers | calls and errors per server, when any session used one |
| Sessions | Sessions | the 200 most recent, with a count on those that ran subagents; select one for its detail |
| Sessions | Session detail | in a panel on the right: its facts, its context timeline, its turns with duration, tool calls and errors, and a waterfall of the spans in the selected turn |
| Sessions | Context timeline | the prompt each model response read, with a rule at each compaction, a table of the compactions, and what filled the context before the selected one |
| Sessions | Run graph | in a session that used subagents: the main agent's turns as a trunk, and each subagent as a branch from the call that spawned it to its return |

![Insights, Footprint view: CO2e with its interval and the change on the period before, the methods compared on a log scale, CO2e by day with whiskers, shares by model, the heaviest sessions, comparisons, and what is exact, estimated and left out](../screenshots/ui-footprint.png)

![Insights, Context view: tokens re-read, the largest context per session, what fills the context, compactions by day, the cost of re-reading, how fast context fills by model, and the heaviest sessions](../screenshots/ui-insights-context.png)

![Insights, Prompts view: prompts sent, the median length, commands and shell lines, pastes and images, prompts by project and by length, by day, a weekday by hour heatmap, and the table by project](../screenshots/ui-prompts.png)

The Prompts view reads the store's `prompts` table, which holds each prompt's size and kind, never its text, so the page cannot show what was typed. It counts every session that has prompts, including one the agent never answered, which the cost views leave out.

![A session's detail: its facts, its turns, and the waterfall of the newest finished turn](../screenshots/ui-session.png)

![A context timeline: the prompt climbs and drops at six compactions, with the table of them and what filled the context before the first](../screenshots/ui-context.png)

![A run graph: two Explore subagents fork from turn 5 and run side by side, a Plan subagent follows, and one subagent in turn 8 reports errors](../screenshots/ui-run-graph.png)

The run graph reads top to bottom in time order. Rows are evenly spaced, so a session idle for a day takes no more room than a busy one, and turns with no subagent between them fold into one row. Two branches side by side ran at the same time. Each branch shows the subagent's type, how long it ran, its tool calls and errors, and its tokens and cost; selecting it shows its spans as a waterfall, and the first subagent is selected when the session opens. The join between a subagent and the call that spawned it is the harness's own record, and a subagent without one is drawn with a dashed line. Claude Code and OpenCode sessions have this today.

The context timeline counts responses along the bottom, not time, for the same reason. The line and the compactions are the harness's own numbers. **By source (estimated)** splits the line into tool results, MCP results and prompts and replies, the same estimate as the live view's context sources. A dashed line across the chart is the model's context window, drawn only when the harness wrote it (Codex). A dashed rule is a compaction the harness did not record: the prompt fell below half its previous size. The summary column is the summary's own size; the after column is the next prompt, which also carries the system prompt and tools, so it is several times larger. The timeline is the main agent's. In a session with subagents, an **Agent** list above the chart switches to a subagent's own timeline. A session synced by an older agent-top gets one at the next `sync`, while its transcript is still on disk. [Reading the context timeline](../context-timeline.md) explains each mark.

Each harness keeps one colour everywhere. A session's detail opens beside the sessions table, which marks the open row, so another session is one click away; `Esc` or **Close** shuts it. It has its own address (`#s/<harness>/<id>`), so it can be reopened or bookmarked. So does each tab and view (`#insights/cost/model`, `#insights/footprint`, `#insights/context`, `#insights/prompts`, `#sessions`, `#tools`; the overview has none), and the browser's Back button steps through them. Links from earlier releases, `#report/<group>` and `#footprint`, open their view. Switching tabs closes the session panel. Opening the page with no address returns to the tab last used.

Each request reads the store afresh, so reloading the page shows the latest `sync` or received telemetry. The view opens the store read-only and cannot change it.

The images, the recording and the demo come from a made-up store that `docs/ui-demo.py` builds; they show no real sessions.

## Who can open it

It listens on `127.0.0.1` unless `--addr` names another address, so only this machine can reach it. It answers only `GET`, and refuses a request whose `Host` header is not its own address or `localhost` on its port, which stops a web page in another tab from reading it under a different name. The page, its script and stylesheet are built into the binary; it loads nothing from anywhere else, and its Content-Security-Policy forbids it.
