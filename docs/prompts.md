---
description: "agent-top prompts counts the prompts you sent to Claude Code, Codex and Gemini CLI, by project, harness, day or hour, and how long they were, from the transcripts on disk."
---

# Prompts

`agent-top prompts` counts the prompts you sent and measures how long they were, grouped by project, harness, day or hour. It reads the Claude Code, Codex and Gemini CLI transcripts already on disk.

The text of a prompt is read to measure it, then dropped. Only its length, word count, line count, image count and whether it held pasted text are kept, so nothing the command prints or returns as JSON contains what you typed.

```sh
agent-top prompts                     # the last 30 days, by project
agent-top prompts --since all         # everything on disk
agent-top prompts --since 2026-12-01  # since a date
agent-top prompts --by harness        # Claude Code, Codex, Gemini CLI
agent-top prompts --by day            # one row per day (UTC)
agent-top prompts --by hour           # when in the day you prompt (UTC)
agent-top prompts --json              # the same, structured
```

The example below uses invented projects and numbers.

```text
agent-top prompts · since 2026-11-23 · by project

PROJECT                PROMPTS SESSIONS    AVG MEDIAN    P90 LONGEST    WORDS  CMDS SHELL PASTED IMAGES
billing-api                412        9    142     61    310    4.1k     9.8k     7     3      9     12
web-frontend               188        5    201     88    455    6.0k     6.3k     2     -      6     21
infra                       64        2     97     40    220     900     1.0k     1     4      -      -
-------------------------------------------------------------------------------------------------------
total                      664       16    154     64    330    6.0k      17k    10     7     15     33

PROMPT LENGTH (characters, typed prompts)
  under 50           270   41%  ████████████
  50 to 199          262   39%  ████████████
  200 to 999         114   17%  █████
  1,000 to 4,999      16    2%  █
  5,000 and over       2    0%
```

## Columns

- **PROJECT** is the last folder of the session's working directory, so `/Users/me/code/billing-api` is `billing-api`. Two repositories with the same folder name share a row.
- **PROMPTS** counts the messages you typed. Slash commands are counted in **CMDS** and `!` shell lines in **SHELL**, not in PROMPTS.
- **SESSIONS** counts the sessions with at least one prompt in the window.
- **AVG**, **MEDIAN**, **P90** and **LONGEST** are typed-prompt lengths in characters. Pasted text counts towards the length.
- **WORDS** totals the words of the typed prompts.
- **PASTED** counts prompts holding text the harness marked as pasted. **IMAGES** counts attached images.

A prompt counts in the window when it was sent at or after `--since`, not when its session last changed.

## What counts as a prompt

Each harness also writes messages in your place, and those are not counted:

- **Claude Code:** background-task notices, the output of local commands and `!` lines, "request interrupted" markers, compaction summaries, and the tasks a subagent is given.
- **Codex:** the environment details and AGENTS.md instructions Codex adds as user messages, and the tasks a subagent is given.
- **Gemini CLI:** tool results, and the tasks a subagent is given.

## Limits

- OpenCode and Kodelet prompts are not counted yet.
- The command reads only transcripts on disk, so a session whose transcript was deleted is missing. The [local store](store/index.md) keeps prompt sizes from the first sync after an upgrade, and the [web view](store/ui.md) shows them under Insights, Prompts, with hours in your local time.
- A resumed Claude Code session can repeat a few earlier prompts in its new transcript. On the machine this was built on, that double-counted 5 of 1,389 prompts.
- Days and hours here are UTC.
