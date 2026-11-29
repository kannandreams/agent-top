---
description: "How agent-top estimates the CO2e, energy and water behind your coding agents: response time × server power from published research, a median and a 90% interval, list price as a cross-check, and your own table when you have one."
---

# Footprint

!!! note "Experimental"
    The methods, their factors and the JSON fields may change between releases.

The **Footprint** view under Insights in [`agent-top ui`](store/ui.md) and `agent-top report --energy` estimate the CO2e, energy and water behind your agents' work. Every figure is a median with a 90% interval and names the method behind it. Nothing needs setting up.

```sh
agent-top ui                                  # Insights, Footprint view
agent-top report --energy                     # last 30 days, by harness
agent-top report --energy --by model --since 7d
agent-top report --energy --json              # co2e_g, energy_wh and water_l as {p5, p50, p95}
```

![The Footprint view: CO2e with its interval and the change on the period before, the methods compared on a log scale, CO2e by day with whiskers, shares by model, the heaviest sessions, comparisons, and what is exact, estimated and left out](screenshots/ui-footprint.png)

## How a session is estimated

No provider publishes energy per request for the models agent-top prices. A session is estimated by the first method that applies to it:

1. **Your table**, when `~/.config/agent-top/energy.toml` lists the session's model.
2. **Response time**, when agent-top has timed its responses (Claude Code, OpenCode, and agents sending OpenTelemetry).
3. **List price**, when the session has a cost.

A session none of them fits is counted as unestimated. The Footprint view shows how the tokens divide between methods.

### Response time

Each response the agent waited for occupied part of an inference server for as long as it took. This method follows Jegham et al., ["How Hungry is AI?"](https://arxiv.org/abs/2505.09598) (2025), which estimated closed models' energy this way from their observed speed:

```
energy = response time × the request's share of the server's power × PUE
```

| Input | Value | Where it comes from |
|---|---|---|
| Response time | from the request to the reply's last block | measured by agent-top; each response counts at most 10 minutes, the Claude API's default request timeout |
| Server | 8 × H100 SXM: 5.6 kW of GPU in a 10.2 kW node | the paper's class for every undisclosed flagship model (Table 1); the 5.6 kW is 8 × 700 W |
| The request's share | batch 4: 10–13.5% of the GPU power and 12.5% of the rest; batch 8: 5.5–7.5% and 6.25%; batch 16: 3.5–4.5% and 3.125% | the paper's Table 5 |
| PUE | 1.14 on AWS, 1.12 on Azure, 1.27 on DeepSeek's own | the paper's Table 1 |

The paper checked the method against the only public figures: 0.42 Wh for a short GPT-4o prompt, against OpenAI's 0.34 Wh; and 1.09 g CO2e per 400-token response against Mistral's own 1.14 g.

### List price

26 Wh for each dollar the session cost at list price. This is the ratio behind the March 2026 [price-scaled Claude Code estimate](https://gist.github.com/mdodkins/9b49624855cc41570c9d1012e0d5d157): its 390, 490, 39 and 1,950 Wh per million input, cache-write, cache-read and output tokens are Opus 4's prices × 26.

It assumes energy follows price, which nobody has measured. A price cut is not an energy cut, so it gives one figure with no interval. It estimates sessions with no response timings: Codex, Gemini CLI and Kodelet today. For every other session it is shown beside response time as a cross-check.

### Your table

Models listed in `energy.toml` are estimated from it instead. See [writing your own table](#writing-your-own-table). Its `[low, high]` becomes the 5th and 95th percentiles, and the midpoint the median.

### Per chat prompt, for reference

Google's 0.24 Wh median Gemini prompt and OpenAI's 0.34 Wh average query, times the number of responses. They describe a chat prompt of a few hundred tokens. An agent response re-reads its whole context, often 50k to 900k tokens (see [Reading the context timeline](context-timeline.md)). They are shown for comparison and never used.

## The interval

The largest unknown in the response-time method is how many requests share a server. Batch 4, 8 and 16 are taken as equally likely, with the utilisation spread evenly within each, and the 5th, 50th and 95th percentiles are computed exactly:

| | kW per request, before PUE |
|---|---:|
| 5th percentile | 0.35 |
| median | 0.65 |
| 95th percentile | 1.30 |

The same assumption holds for every response, so their uncertainty moves together. A month's interval is the sum of its days' intervals and is as wide, in proportion, as one day's. On the CO2e by day chart, a day twice as high is twice as much work, whatever the true figure turns out to be.

## Carbon and water

The model's maker decides the host, its PUE, its grid and its water, all from the same paper's Table 1. This is an assumption: no provider says where a request ran.

| Models | Host | kg CO2e per kWh | Water on site, L/kWh | Water off site, L/kWh |
|---|---|---:|---:|---:|
| `claude-*` | AWS | 0.287 | 0.18 | 5.11 |
| `gpt-*`, `o1`, `o3`, `o4`, `codex-*` | Azure | 0.35 | 0.30 | 4.35 |
| `deepseek-*` | DeepSeek | 0.6 | 1.20 | 6.016 |
| anything else | the spread of the three | 0.287–0.6 | 0.18–1.20 | 4.35–6.016 |

The grid figures are location-based. Water is the data centre's own use (energy ÷ PUE × on-site) plus the water used to generate the electricity (energy × off-site), which is most of it.

## What is left out

- Training the models.
- Manufacturing the hardware.
- Idle capacity kept in reserve.
- This machine and the network.

## What has been published

Read 2026-11-28. None of these is a measurement of a Claude or GPT model on agent work.

| Source | Figure | What it covers |
|---|---|---|
| Anthropic | none | No energy, emissions or water figure per request or per token. |
| OpenAI ([June 2025](https://blog.samaltman.com/the-gentle-singularity)) | 0.34 Wh per average ChatGPT query | No method, no prompt length. |
| Google ([arXiv 2508.15734](https://arxiv.org/abs/2508.15734)) | 0.24 Wh and 0.03 g CO2e per median Gemini Apps text prompt, May 2025 | Accelerators, host CPU and memory, idle reserved machines, data-centre overhead (PUE 1.09). Market-based emissions. No per-token figure, no prompt length. |
| Mistral ([July 2025](https://mistral.ai/news/our-contribution-to-a-global-environmental-standard-for-ai)) | 1.14 g CO2e per 400-token Le Chat response | A life-cycle study including server manufacturing. No Wh figure. |
| [Jegham et al.](https://arxiv.org/abs/2505.09598) (2025) | 0.95 Wh for a Claude 3.7 Sonnet query of 100 tokens in and 300 out | Response time from public benchmarks × an 8-GPU server's power at an assumed batch size × PUE. The response-time method above. |
| [EcoLogits](https://ecologits.ai/latest/methodology/llm_inference/) | GPU energy per output token from the model's active parameters, times the GPUs needed to hold it, times PUE | A model of inference, not a measurement. Input and cache tokens do not appear. Closed models' sizes are estimates. |
| [A Claude Code estimate](https://gist.github.com/mdodkins/9b49624855cc41570c9d1012e0d5d157) (March 2026) | 390 Wh per million input, 490 cache write, 39 cache read, 1,950 output | Scales energy with price. The list-price method above. |

## Writing your own table

Put it at `~/.config/agent-top/energy.toml`, or point `AGENT_TOP_ENERGY` at a file. Figures are watt-hours per million tokens. Any figure can be one number or a `[low, high]` range.

```toml
[grid]
gco2e_per_kwh = [94, 420]
source = "Google 2024 market-based (arXiv 2508.15734) to a US grid average"
checked = "2026-11-28"

[models."claude-opus-5-5"]
input = 390
cache_write = 490
cache_read = 39
output = 1950
source = "March 2026 price-scaled Claude Code estimate"
checked = "2026-11-28"
```

- `[grid]` is required, and every entry needs a `source` and a `checked` date as `YYYY-MM-DD`. A file that breaks either rule is refused whole, with a message naming the entry.
- Model ids match exactly, as the report prints them. `claude-opus-5-5` does not cover `claude-opus-5`. Models with no entry keep the built-in methods.

**EcoLogits at Claude 3 Opus size**, output only, if you prefer it:

```toml
input = 0
cache_write = 0
cache_read = 0
output = [10100, 28000]
```

These come from EcoLogits' fit, 1.17×10⁻⁶ · e^(−0.0112·64) · P + 4.05×10⁻⁵ Wh per output token per GPU, with P the active parameters in billions. At 200B active, times 60 GPUs and a PUE of 1.09, it gives 10,100 Wh per million; at 600B, times 64 GPUs and 1.14, 28,000.

## In the JSON

With `--energy`, `agent-top report --json` has a `footprint` object in each group and in the total. From the demo's invented store:

```json
"footprint": {
  "estimated": true,
  "co2e_g": { "p5": 500.9, "p50": 936.8, "p95": 1871.2 },
  "energy_wh": { "p5": 1455.5, "p50": 2722.4, "p95": 5437.2 },
  "water_l": { "p5": 7.4, "p50": 13.9, "p95": 27.8 },
  "tokens_by_method": { "table": 0, "time": 330175695, "price": 74700, "none": 0 },
  "sessions": 60,
  "responses_timed": 2973,
  "inference_hours": 3.66,
  "methods": { "table": {...}, "time": {...}, "price": {...}, "per_prompt_wh": { "low": 713.5, "high": 1010.8 } }
}
```

The top level has `previous` (the window of the same length before), `footprint_assumptions` (the factors above and their sources) and `energy_table`. With your table, each group also keeps the `estimate` object from earlier releases.

## Limits

- Response time is measured at the client, so it includes network and queueing time. That can only overstate.
- The server is a published model of one, not Anthropic's or OpenAI's fleet, which also run accelerators other than H100.
- Long contexts need more memory per request, so they probably run at smaller batches. The interval includes batch 4, not smaller.
- A session is estimated with its own model. Subagent tokens are counted in their session, so a subagent on another model is estimated with the session model's factors.
- The live view does not show the footprint.
