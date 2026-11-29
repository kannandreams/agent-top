//! Footprint: energy, CO2e and water for a set of sessions, by named methods
//! with sources, as a median and a 90% interval (RFC-112, DEC-031).
//!
//! A session is estimated by the first method that applies:
//!
//! 1. **Your table**: the user's `energy.toml` (RFC-111), when it lists the
//!    session's model. Its `[low, high]` becomes the 5th and 95th percentiles,
//!    with the midpoint as the median.
//! 2. **Response time** (M-time): each response's duration, from its
//!    inference span, times the share of an 8-GPU H100 inference node one
//!    request occupies, times the host's PUE. From Jegham et al., "How Hungry
//!    is AI?" (arXiv 2505.09598v6): Table 1 for the node's 10.2 kW critical
//!    power and the hosts' PUE, carbon and water factors, Table 5 for the
//!    request's share at batch 4, 8 and 16. The 5.6 kW GPU part is 8 × the
//!    H100 SXM's 700 W; the rest of the 10.2 kW is ours to assign to the host.
//! 3. **List price** (M-price): 26 Wh per dollar of cost at list price, the
//!    ratio behind the March 2026 price-scaled table (390, 490, 39 and 1,950
//!    Wh per million input, cache-write, cache-read and output tokens are Opus
//!    4's prices × 26). A single figure: nobody has measured that energy
//!    follows price, so no interval is claimed for it.
//!
//! Anything else is unestimated.
//!
//! **Quantiles.** Batch size is the largest unknown in M-time. Batch 4, 8 and
//! 16 are taken as equally likely and the utilisation as uniform within each
//! batch's range, so the request's power is an equal mixture of three uniform
//! distributions and its quantiles are exact. The same assumption holds for
//! every response, so the uncertainty is fully correlated: a sum's quantiles
//! are the sums of the parts' quantiles, and adding a month of sessions never
//! narrows the interval.
//!
//! **Hosts.** The grid factor, PUE and water come from where the model is
//! served, which no provider states per request. The host is assumed from the
//! model's maker. A model with no known maker gets the spread of the published
//! hosts. Location-based grid factors throughout.

use crate::energy::{self, Range};
use crate::model::TokenUsage;

/// A response longer than this was not one request: the Claude API's default
/// request timeout is 10 minutes, so a longer inference span includes a pause.
/// Each span counts at most this much.
pub const MAX_RESPONSE_MS: u64 = 600_000;

/// Watt-hours per dollar of list price (M-price). See the module docs.
pub const WH_PER_USD: f64 = 26.0;

/// The 8-GPU node's GPU power, kW: 8 × 700 W H100 SXM.
const P_GPU_KW: f64 = 5.6;
/// The rest of the node's 10.2 kW critical power (Jegham Table 1).
const P_OTHER_KW: f64 = 10.2 - P_GPU_KW;
/// One request's share of the node's GPU and other power at batch 4, 8 and
/// 16: (GPU low, GPU high, other). Jegham Table 5.
const SHARES: [(f64, f64, f64); 3] = [(0.10, 0.135, 0.125), (0.055, 0.075, 0.0625), (0.035, 0.045, 0.03125)];

/// The published per-prompt figures, Wh: Google's median Gemini prompt and
/// OpenAI's average ChatGPT query. For comparison only.
pub const PER_PROMPT_WH: Range = Range { low: 0.24, high: 0.34 };

/// A figure as its 5th percentile, median and 95th percentile.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Quantiles {
    pub p5: f64,
    pub p50: f64,
    pub p95: f64,
}

impl Quantiles {
    pub const ZERO: Quantiles = Quantiles { p5: 0.0, p50: 0.0, p95: 0.0 };

    pub fn exact(v: f64) -> Quantiles {
        Quantiles { p5: v, p50: v, p95: v }
    }

    /// A range known only by its bounds: the bounds as the 5th and 95th
    /// percentiles, the midpoint as the median.
    pub fn of_range(r: Range) -> Quantiles {
        Quantiles { p5: r.low, p50: (r.low + r.high) / 2.0, p95: r.high }
    }

    pub fn plus(self, o: Quantiles) -> Quantiles {
        Quantiles { p5: self.p5 + o.p5, p50: self.p50 + o.p50, p95: self.p95 + o.p95 }
    }

    pub fn scale(self, k: f64) -> Quantiles {
        Quantiles { p5: self.p5 * k, p50: self.p50 * k, p95: self.p95 * k }
    }

    /// Quantile by quantile: both figures are at their low ends together.
    fn times(self, o: Quantiles) -> Quantiles {
        Quantiles { p5: self.p5 * o.p5, p50: self.p50 * o.p50, p95: self.p95 * o.p95 }
    }

    pub fn is_zero(&self) -> bool {
        self.p95 == 0.0
    }

    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!({ "p5": self.p5, "p50": self.p50, "p95": self.p95 })
    }
}

/// The q-quantile of an equal mixture of uniform distributions, by bisection
/// on the mixture's CDF.
fn mixture_quantile(parts: &[(f64, f64)], q: f64) -> f64 {
    let cdf = |x: f64| {
        parts
            .iter()
            .map(|&(a, b)| {
                if x <= a {
                    0.0
                } else if x >= b || b <= a {
                    1.0
                } else {
                    (x - a) / (b - a)
                }
            })
            .sum::<f64>()
            / parts.len() as f64
    };
    let (mut lo, mut hi) = parts.iter().fold((f64::MAX, f64::MIN), |(l, h), &(a, b)| (l.min(a), h.max(b)));
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if cdf(mid) < q { lo = mid } else { hi = mid }
    }
    (lo + hi) / 2.0
}

/// One request's power on the node, kW, before PUE.
pub fn request_power_kw() -> Quantiles {
    let parts: Vec<(f64, f64)> =
        SHARES.iter().map(|&(lo, hi, other)| (P_GPU_KW * lo + P_OTHER_KW * other, P_GPU_KW * hi + P_OTHER_KW * other)).collect();
    Quantiles { p5: mixture_quantile(&parts, 0.05), p50: mixture_quantile(&parts, 0.5), p95: mixture_quantile(&parts, 0.95) }
}

/// Where a model is assumed to run, and that place's factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Host {
    pub name: &'static str,
    pub pue: Range,
    /// kg CO2e per kWh, location-based.
    pub kg_co2e_per_kwh: Range,
    /// Litres per kWh at the data centre (on-site) and for generating the
    /// electricity (off-site).
    pub wue_site: Range,
    pub wue_source: Range,
}

const fn one(v: f64) -> Range {
    Range { low: v, high: v }
}

pub const AWS: Host = Host { name: "AWS", pue: one(1.14), kg_co2e_per_kwh: one(0.287), wue_site: one(0.18), wue_source: one(5.11) };
pub const AZURE: Host = Host { name: "Azure", pue: one(1.12), kg_co2e_per_kwh: one(0.35), wue_site: one(0.30), wue_source: one(4.35) };
pub const DEEPSEEK: Host =
    Host { name: "DeepSeek", pue: one(1.27), kg_co2e_per_kwh: one(0.6), wue_site: one(1.20), wue_source: one(6.016) };
/// The spread of the published hosts, for a model whose host is not known.
pub const UNKNOWN: Host = Host {
    name: "unknown",
    pue: Range { low: 1.12, high: 1.27 },
    kg_co2e_per_kwh: Range { low: 0.287, high: 0.6 },
    wue_site: Range { low: 0.18, high: 1.20 },
    wue_source: Range { low: 4.35, high: 6.016 },
};

/// The host assumed from the model's maker. A heuristic, and labelled so.
pub fn host_of(model: Option<&str>) -> Host {
    let m = model.unwrap_or_default().trim().to_ascii_lowercase();
    let m = m.rsplit('/').next().unwrap_or_default();
    if m.starts_with("claude") {
        AWS
    } else if m.starts_with("gpt")
        || m.starts_with("codex")
        || ["o1", "o3", "o4"].iter().any(|p| m == *p || m.starts_with(&format!("{p}-")))
    {
        AZURE
    } else if m.starts_with("deepseek") {
        DEEPSEEK
    } else {
        UNKNOWN
    }
}

/// Which method estimated a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Table,
    Time,
    Price,
    None,
}

impl Method {
    pub fn key(self) -> &'static str {
        match self {
            Method::Table => "table",
            Method::Time => "time",
            Method::Price => "price",
            Method::None => "none",
        }
    }
}

/// What the footprint needs from one session.
#[derive(Debug, Clone, Copy, Default)]
pub struct Activity<'a> {
    pub model: Option<&'a str>,
    pub usage: TokenUsage,
    pub cost_usd: f64,
    pub unpriced_tokens: u64,
    /// Responses with a measured duration, and their summed duration, each
    /// already capped at `MAX_RESPONSE_MS`.
    pub responses_timed: u64,
    pub inference_ms: u64,
}

/// One method's figure over the sessions it can estimate, whether or not it
/// was the method chosen for them. For the methods strip.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MethodSum {
    pub energy_wh: Quantiles,
    pub co2e_g: Quantiles,
    pub tokens: u64,
    pub sessions: u64,
}

impl MethodSum {
    fn add(&mut self, o: &MethodSum) {
        self.energy_wh = self.energy_wh.plus(o.energy_wh);
        self.co2e_g = self.co2e_g.plus(o.co2e_g);
        self.tokens += o.tokens;
        self.sessions += o.sessions;
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "energy_wh": self.energy_wh.to_json(),
            "co2e_g": self.co2e_g.to_json(),
            "tokens": self.tokens,
            "sessions": self.sessions,
        })
    }
}

/// A set of sessions' footprint, summed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Footprint {
    pub energy_wh: Quantiles,
    pub co2e_g: Quantiles,
    pub water_l: Quantiles,
    /// Tokens by the method that estimated them; `none` is unestimated.
    pub tokens_table: u64,
    pub tokens_time: u64,
    pub tokens_price: u64,
    pub tokens_none: u64,
    pub sessions: u64,
    pub responses_timed: u64,
    pub inference_ms: u64,
    /// Each method alone, over every session it covers.
    pub by_table: MethodSum,
    pub by_time: MethodSum,
    pub by_price: MethodSum,
}

fn co2e_g(energy_wh: Quantiles, host: &Host) -> Quantiles {
    // Wh × kg/kWh = g.
    energy_wh.times(Quantiles::of_range(host.kg_co2e_per_kwh))
}

fn water_l(energy_wh: Quantiles, host: &Host) -> Quantiles {
    let per_kwh = Quantiles::of_range(Range {
        low: host.wue_site.low / host.pue.high + host.wue_source.low,
        high: host.wue_site.high / host.pue.low + host.wue_source.high,
    });
    energy_wh.scale(1.0 / 1000.0).times(per_kwh)
}

impl Footprint {
    /// One session, by the first method that applies.
    pub fn session(a: &Activity, table: &energy::Table) -> Footprint {
        let host = host_of(a.model);
        let tokens = a.usage.total();
        let mut f = Footprint { sessions: 1, responses_timed: a.responses_timed, inference_ms: a.inference_ms, ..Footprint::default() };

        let listed = table.is_usable() && a.model.and_then(|m| table.entry(m)).is_some();
        if listed {
            let e = table.estimate(a.model, &a.usage);
            f.by_table =
                MethodSum { energy_wh: Quantiles::of_range(e.energy_wh), co2e_g: Quantiles::of_range(e.co2e_g), tokens, sessions: 1 };
        }
        if a.inference_ms > 0 {
            let hours = a.inference_ms as f64 / 3_600_000.0;
            let energy = request_power_kw().times(Quantiles::of_range(host.pue)).scale(hours * 1000.0);
            f.by_time = MethodSum { energy_wh: energy, co2e_g: co2e_g(energy, &host), tokens, sessions: 1 };
        }
        let priced = tokens.saturating_sub(a.unpriced_tokens);
        if a.cost_usd > 0.0 {
            let energy = Quantiles::exact(a.cost_usd * WH_PER_USD);
            f.by_price = MethodSum { energy_wh: energy, co2e_g: co2e_g(energy, &host), tokens: priced, sessions: 1 };
        }

        let (chosen, method) = if listed {
            (f.by_table, Method::Table)
        } else if a.inference_ms > 0 {
            (f.by_time, Method::Time)
        } else if a.cost_usd > 0.0 {
            (f.by_price, Method::Price)
        } else {
            (MethodSum::default(), Method::None)
        };
        f.energy_wh = chosen.energy_wh;
        f.co2e_g = chosen.co2e_g;
        f.water_l = water_l(chosen.energy_wh, &host);
        match method {
            Method::Table => f.tokens_table = tokens,
            Method::Time => f.tokens_time = tokens,
            Method::Price => {
                f.tokens_price = priced;
                f.tokens_none = a.unpriced_tokens.min(tokens);
            }
            Method::None => f.tokens_none = tokens,
        }
        f
    }

    /// The method that estimated a single session's footprint.
    pub fn method(&self) -> Method {
        if self.tokens_table > 0 {
            Method::Table
        } else if self.tokens_time > 0 {
            Method::Time
        } else if self.tokens_price > 0 {
            Method::Price
        } else {
            Method::None
        }
    }

    pub fn add(&mut self, o: &Footprint) {
        self.energy_wh = self.energy_wh.plus(o.energy_wh);
        self.co2e_g = self.co2e_g.plus(o.co2e_g);
        self.water_l = self.water_l.plus(o.water_l);
        self.tokens_table += o.tokens_table;
        self.tokens_time += o.tokens_time;
        self.tokens_price += o.tokens_price;
        self.tokens_none += o.tokens_none;
        self.sessions += o.sessions;
        self.responses_timed += o.responses_timed;
        self.inference_ms += o.inference_ms;
        self.by_table.add(&o.by_table);
        self.by_time.add(&o.by_time);
        self.by_price.add(&o.by_price);
    }

    /// A fraction `k` of this footprint, for spreading one session over the
    /// days its responses ran. Counts are scaled and rounded.
    pub fn share(&self, k: f64) -> Footprint {
        let n = |v: u64| (v as f64 * k).round() as u64;
        let m = |s: MethodSum| MethodSum {
            energy_wh: s.energy_wh.scale(k),
            co2e_g: s.co2e_g.scale(k),
            tokens: n(s.tokens),
            sessions: s.sessions,
        };
        Footprint {
            energy_wh: self.energy_wh.scale(k),
            co2e_g: self.co2e_g.scale(k),
            water_l: self.water_l.scale(k),
            tokens_table: n(self.tokens_table),
            tokens_time: n(self.tokens_time),
            tokens_price: n(self.tokens_price),
            tokens_none: n(self.tokens_none),
            sessions: self.sessions,
            responses_timed: n(self.responses_timed),
            inference_ms: n(self.inference_ms),
            by_table: m(self.by_table),
            by_time: m(self.by_time),
            by_price: m(self.by_price),
        }
    }

    /// The shape `report --json` and the web API both use.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "estimated": true,
            "co2e_g": self.co2e_g.to_json(),
            "energy_wh": self.energy_wh.to_json(),
            "water_l": self.water_l.to_json(),
            "tokens_by_method": {
                "table": self.tokens_table,
                "time": self.tokens_time,
                "price": self.tokens_price,
                "none": self.tokens_none,
            },
            "sessions": self.sessions,
            "responses_timed": self.responses_timed,
            "inference_hours": self.inference_ms as f64 / 3_600_000.0,
            "methods": {
                "table": self.by_table.to_json(),
                "time": self.by_time.to_json(),
                "price": self.by_price.to_json(),
                "per_prompt_wh": {
                    "low": self.responses_timed as f64 * PER_PROMPT_WH.low,
                    "high": self.responses_timed as f64 * PER_PROMPT_WH.high,
                },
            },
        })
    }
}

/// The assumptions behind the built-in methods, for a page or `--json` to show
/// beside the figures.
pub fn assumptions() -> serde_json::Value {
    let p = request_power_kw();
    let hosts: Vec<serde_json::Value> = [AWS, AZURE, DEEPSEEK, UNKNOWN]
        .iter()
        .map(|h| {
            serde_json::json!({
                "name": h.name,
                "pue": h.pue.to_json(),
                "kg_co2e_per_kwh": h.kg_co2e_per_kwh.to_json(),
                "wue_site": h.wue_site.to_json(),
                "wue_source": h.wue_source.to_json(),
            })
        })
        .collect();
    serde_json::json!({
        "request_power_kw": p.to_json(),
        "node": "8 × H100 SXM (5.6 kW GPU) in a 10.2 kW node, batch 4, 8 or 16",
        "max_response_s": MAX_RESPONSE_MS / 1000,
        "wh_per_usd": WH_PER_USD,
        "per_prompt_wh": { "low": PER_PROMPT_WH.low, "high": PER_PROMPT_WH.high },
        "hosts": hosts,
        "sources": {
            "time": "Jegham et al., How Hungry is AI? (arXiv 2505.09598v6), Tables 1 and 5",
            "price": "March 2026 price-scaled Claude Code table: Opus 4 list prices × 26 Wh/$",
            "per_prompt": "Google 0.24 Wh median Gemini prompt (arXiv 2508.15734); OpenAI 0.34 Wh average query (June 2025)",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol * b.abs()
    }

    #[test]
    fn the_request_power_quantiles_are_the_rfc_s() {
        let p = request_power_kw().scale(AWS.pue.low);
        assert!(close(p.p5, 0.397, 0.005), "{p:?}");
        assert!(close(p.p50, 0.743, 0.005), "{p:?}");
        assert!(close(p.p95, 1.484, 0.005), "{p:?}");
    }

    #[test]
    fn forty_hours_of_claude_responses_come_out_at_the_rfc_s_power() {
        // Invented: 40 hours of timed Claude responses and $2,000 at list price.
        let a = Activity {
            model: Some("claude-opus-5-5"),
            usage: TokenUsage { cache_read: 1_000_000, ..TokenUsage::default() },
            cost_usd: 2000.0,
            responses_timed: 18_000,
            inference_ms: 40 * 3_600_000,
            ..Activity::default()
        };
        let f = Footprint::session(&a, &energy::Table::default());
        assert_eq!(f.method(), Method::Time);
        // 40 h × 0.348 / 0.652 / 1.302 kW × PUE 1.14.
        assert!(close(f.energy_wh.p5 / 1000.0, 15.88, 0.005), "{:?}", f.energy_wh);
        assert!(close(f.energy_wh.p50 / 1000.0, 29.71, 0.005), "{:?}", f.energy_wh);
        assert!(close(f.energy_wh.p95 / 1000.0, 59.35, 0.005), "{:?}", f.energy_wh);
        // × 0.287 kg per kWh on AWS.
        assert!(close(f.co2e_g.p50 / 1000.0, 8.527, 0.005), "{:?}", f.co2e_g);
        assert!(close(f.by_price.energy_wh.p50 / 1000.0, 52.0, 1e-9), "{:?}", f.by_price);
    }

    #[test]
    fn a_session_without_timings_falls_back_to_its_price_and_unpriced_tokens_stay_unestimated() {
        let a = Activity {
            model: Some("gpt-5.5"),
            usage: TokenUsage { input: 900, output: 100, ..TokenUsage::default() },
            cost_usd: 1.0,
            unpriced_tokens: 0,
            ..Activity::default()
        };
        let f = Footprint::session(&a, &energy::Table::default());
        assert_eq!(f.method(), Method::Price);
        assert_eq!(f.energy_wh, Quantiles::exact(26.0));
        assert_eq!(f.co2e_g, Quantiles::exact(26.0 * 0.35));
        let none = Footprint::session(&Activity { cost_usd: 0.0, unpriced_tokens: 1000, ..a }, &energy::Table::default());
        assert_eq!((none.method(), none.tokens_none), (Method::None, 1000));
        assert!(none.co2e_g.is_zero());
    }

    #[test]
    fn the_user_s_table_wins_for_the_models_it_lists() {
        let text = "[grid]\ngco2e_per_kwh = 100\nsource = \"s\"\nchecked = \"2026-11-29\"\n\n[models.\"m\"]\ninput = 1\ncache_write = 1\ncache_read = 1\noutput = [1, 3]\nsource = \"s\"\nchecked = \"2026-11-29\"\n";
        let t = energy::build(text, "/tmp/e.toml".into());
        let a = Activity {
            model: Some("m"),
            usage: TokenUsage { output: 1_000_000, ..TokenUsage::default() },
            inference_ms: 1000,
            ..Activity::default()
        };
        let f = Footprint::session(&a, &t);
        assert_eq!(f.method(), Method::Table);
        assert_eq!(f.energy_wh, Quantiles { p5: 1.0, p50: 2.0, p95: 3.0 });
        assert!(!f.by_time.energy_wh.is_zero(), "the other methods are still computed for comparison");
    }

    #[test]
    fn sums_never_narrow_the_interval() {
        let a = Activity { model: Some("claude-x"), inference_ms: 3_600_000, ..Activity::default() };
        let one = Footprint::session(&a, &energy::Table::default());
        let mut two = one;
        two.add(&one);
        assert!(close(two.co2e_g.p95 / two.co2e_g.p5, one.co2e_g.p95 / one.co2e_g.p5, 1e-9));
    }

    #[test]
    fn hosts_follow_the_model_s_maker() {
        assert_eq!(host_of(Some("claude-opus-5-5")).name, "AWS");
        assert_eq!(host_of(Some("anthropic/claude-sonnet-5")).name, "AWS");
        assert_eq!(host_of(Some("gpt-5.6-sol")).name, "Azure");
        assert_eq!(host_of(Some("o3")).name, "Azure");
        assert_eq!(host_of(Some("deepseek-v4-pro")).name, "DeepSeek");
        assert_eq!(host_of(Some("gemini-3.1-pro")).name, "unknown");
        assert_eq!(host_of(Some("omni")).name, "unknown");
        assert_eq!(host_of(None).name, "unknown");
    }
}
