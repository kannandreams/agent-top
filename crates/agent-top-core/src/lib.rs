//! agent-top-core: discovery, accounting and process-tree model for agent-top.
//!
//! This crate has no terminal dependencies. It answers one question: "which
//! coding agents are on this machine right now, what are they doing, and what
//! have they spent?" The TUI crate renders the answer; `--json` prints it.

pub mod advice;
pub mod collector;
pub mod energy;
pub mod footprint;
pub mod harness;
pub mod jsonl;
pub mod model;
mod openfiles;
pub mod otlp;
#[cfg(feature = "decode")]
pub mod otlp_decode;
pub mod pricing;
pub mod process;
pub mod recap;

pub use collector::{Collector, CollectorOptions};
pub use model::*;
