//! agent-top: htop for local coding agents.

mod app;
mod context_view;
mod format;
mod insights;
mod listen;
mod pane;
mod prompt_insights;
mod prompts;
mod recap;
mod report;
mod sql;
mod theme;
mod trace;
mod ui;
mod update;
mod web;

use agent_top_core::{Collector, CollectorOptions, Snapshot};
use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::Shell;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Where to read the full, current changelog, printed by the upgrade nudge and
/// `--whats-new` so a stale binary can still point at what is new.
pub(crate) const CHANGELOG_URL: &str = "https://github.com/kannandreams/agent-top/blob/main/CHANGELOG.md";
/// This build's version.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The changelog embedded at build time (see build.rs).
const CHANGELOG: &str = include_str!(concat!(env!("OUT_DIR"), "/changelog.md"));

/// Print the most recent changelog sections baked into this build, then the
/// link for anything newer. Honest about the limit: a binary cannot know the
/// latest version without a network call it will not make, so it shows what it
/// shipped with and points at the online changelog for the rest.
fn print_whats_new() {
    println!("agent-top {VERSION}\n");
    // The changelog is newest-first; show the first few `## [` sections.
    let mut shown = 0;
    for line in CHANGELOG.lines() {
        if line.starts_with("## [") {
            shown += 1;
            if shown > 4 {
                break;
            }
        }
        if shown >= 1 {
            println!("{line}");
        }
    }
    println!("\nNewer versions may exist; this is only what this build shipped with.");
    println!("Full and current changelog: {CHANGELOG_URL}");
}

#[derive(Parser, Debug)]
#[command(name = "agent-top", version, about = "htop for local coding agents", long_about = None,
    after_help = "Upgrade: brew upgrade agent-top | cargo install agent-top\nWhat's new: agent-top --whats-new")]
struct Cli {
    /// Print one snapshot as JSON and exit.
    #[arg(long)]
    json: bool,
    /// Print one plain-text table and exit.
    #[arg(long)]
    once: bool,
    /// Refresh interval in milliseconds.
    #[arg(long, default_value_t = 1000)]
    interval_ms: u64,
    /// Keep showing stopped sessions for this many minutes after their last write.
    #[arg(long, default_value_t = 30)]
    stopped_window_min: u64,
    /// Print the effective price table, showing which entries a user file
    /// overrode, and exit.
    #[arg(long)]
    prices: bool,
    /// Print a shell completion script and exit. Homebrew installs these for
    /// you; otherwise source the output from your shell's startup file.
    #[arg(long, value_name = "SHELL")]
    completions: Option<Shell>,
    /// Render a snapshot saved by `--json` instead of scanning this machine.
    /// Every key still works, so a bug report can be inspected as the reporter
    /// saw it. Nothing on the local machine is read.
    #[arg(long, value_name = "FILE")]
    replay: Option<PathBuf>,
    /// Print what is new in this build's changelog and how to upgrade, then
    /// exit. Reads only the changelog compiled into the binary; makes no
    /// network call.
    #[arg(long)]
    whats_new: bool,
    /// Colours: `auto` asks the terminal whether it is dark or light, `dark`
    /// is Catppuccin Mocha, `light` is Catppuccin Latte. `AGENT_TOP_THEME`
    /// sets the same thing for every run; the flag wins.
    #[arg(long, value_enum, default_value_t = theme::ThemeChoice::Auto, value_name = "THEME")]
    theme: theme::ThemeChoice,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Export one session's tool calls as a trace file, for Perfetto and the
    /// like. Reads the whole transcript, so it works on sessions that ended
    /// long ago and on harnesses with no telemetry of their own. Writes a
    /// file; never contacts a collector.
    Trace {
        /// A session id, a unique prefix of one, or a path to a transcript.
        #[arg(long, value_name = "ID|FILE")]
        session: String,
        /// Output format.
        #[arg(long, value_enum, default_value_t = trace::Format::Chrome)]
        format: trace::Format,
        /// Write here instead of standard output.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Also POST the document to this OTLP/HTTP traces URL, for example
        /// http://localhost:4318/v1/traces. The only network call agent-top
        /// ever makes, and only when you type the address. OTLP format only.
        #[arg(long, value_name = "URL")]
        endpoint: Option<String>,
    },
    /// What the agents have cost, across every harness, from the transcripts
    /// already on disk and, when there is one, the local store, which keeps
    /// sessions whose transcripts were deleted. Reads history, not the live
    /// snapshot; nothing is written and nothing leaves the machine.
    Report {
        /// How far back to look: `all`, a duration like `7d` / `12h` / `2w`,
        /// or a date `YYYY-MM-DD`.
        #[arg(long, default_value = "30d", value_name = "WHEN")]
        since: String,
        /// What to group the rows by.
        #[arg(long, value_enum, default_value_t = report::GroupBy::Harness)]
        by: report::GroupBy,
        /// Print the report as JSON instead of a table.
        #[arg(long)]
        json: bool,
        /// The local store to read; the same default as `sync`.
        #[arg(long, value_name = "FILE", conflicts_with = "no_store")]
        db: Option<PathBuf>,
        /// Read only the transcripts on disk, not the local store.
        #[arg(long)]
        no_store: bool,
        /// Experimental. Add the footprint: CO2e, energy and water as a median and a
        /// 90% interval, from each response's duration (Jegham et al. 2025) or, without
        /// timings, list price. Models in ~/.config/agent-top/energy.toml use it instead.
        #[arg(long)]
        energy: bool,
    },
    /// Play an animated year in review from available local sessions.
    Recap {
        /// Calendar year in UTC (defaults to this year).
        #[arg(value_parser = clap::value_parser!(u16).range(1970..=9999))]
        year: Option<u16>,
        /// Print a static summary. Automatic when piped.
        #[arg(long)]
        plain: bool,
        /// Preview with invented sessions without reading local history.
        #[arg(long, conflicts_with_all = ["db", "no_store"])]
        demo: bool,
        /// The local store to read, as for report.
        #[arg(long, value_name = "FILE", conflicts_with = "no_store")]
        db: Option<PathBuf>,
        /// Use only the transcripts still on disk.
        #[arg(long)]
        no_store: bool,
    },
    /// How many prompts you sent, by project, harness, day or hour, and how
    /// long they were. Reads the Claude Code, Codex and Gemini CLI
    /// transcripts on disk. A prompt's text is measured, never kept or shown.
    Prompts {
        /// How far back to look: `all`, a duration like `7d` / `12h` / `2w`,
        /// or a date `YYYY-MM-DD`.
        #[arg(long, default_value = "30d", value_name = "WHEN")]
        since: String,
        /// What to group the rows by. A project is the last folder of the
        /// session's working directory.
        #[arg(long, value_enum, default_value_t = prompts::GroupBy::Project)]
        by: prompts::GroupBy,
        /// Print the result as JSON instead of a table.
        #[arg(long)]
        json: bool,
    },
    /// Keep what the transcripts say in a local SQLite file, so the numbers
    /// outlive a harness deleting its history. Reads every transcript that
    /// changed since the last sync; writes only the store file.
    Sync {
        /// Only read transcripts written since then: `all`, a duration like
        /// `7d` / `12h` / `2w`, or a date `YYYY-MM-DD`.
        #[arg(long, default_value = "all", value_name = "WHEN")]
        since: String,
        /// The store file. Default: `AGENT_TOP_DB`, else
        /// `$XDG_DATA_HOME/agent-top/agent-top.db`, else
        /// `~/.local/share/agent-top/agent-top.db`.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print what the sync did as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Sync the local store on an interval until stopped, for a terminal tab
    /// or a launchd or systemd service. Prints a line when a sync stores
    /// something or a transcript cannot be read.
    Serve {
        /// Seconds between syncs.
        #[arg(long, default_value_t = 60, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..))]
        interval: u64,
        /// The store file; the same default as `sync`.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Also accept OpenTelemetry spans (OTLP/HTTP, protobuf or JSON) at
        /// this address, for example 127.0.0.1:4318, and keep them in the
        /// store. No port is opened without it.
        #[arg(long, value_name = "ADDR")]
        listen: Option<String>,
    },
    /// Open a read-only web view of the local store: cost over time, by
    /// project and model, tool latency, MCP servers, and each session's spans.
    Ui {
        /// Where to serve it. Loopback by default, so only this machine can open it.
        #[arg(long, default_value = web::DEFAULT_ADDR, value_name = "ADDR")]
        addr: String,
        /// The store file; the same default as `sync`.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
    },
    /// Query the local store `sync` fills, read-only. Tables: sessions,
    /// spans, subagents, mcp_calls, context_points, compactions,
    /// compaction_sources, prompts, sources. Views: cost_by_day,
    /// cost_by_harness, cost_by_model, cost_by_project, tool_latency,
    /// mcp_errors, compactions_by_day, prompts_by_day.
    Sql {
        /// One SQL statement, for example
        /// "select * from cost_by_project order by cost_usd desc limit 10".
        #[arg(value_name = "QUERY", required_unless_present = "schema")]
        query: Option<String>,
        /// List the tables and views with their columns, and exit.
        #[arg(long, conflicts_with = "query")]
        schema: bool,
        /// The store file; the same default as `sync`.
        #[arg(long, value_name = "FILE")]
        db: Option<PathBuf>,
        /// Print the rows as a JSON array of objects.
        #[arg(long, conflicts_with = "csv")]
        json: bool,
        /// Print the rows as CSV.
        #[arg(long)]
        csv: bool,
    },
    /// Start on the slowest-tools panel, filling the terminal. Same keys as
    /// the main view; q quits. Meant for a second pane or window.
    Slow,
    /// Start on the failed-tool-calls panel, filling the terminal.
    Fails,
    /// Start on the advice panel, filling the terminal.
    Advice,
    /// Start on the MCP servers panel, every server under every agent and
    /// the orphans, filling the terminal.
    Mcp,
}

impl Command {
    /// The panel a view subcommand starts on; `None` for the others.
    fn panel(&self) -> Option<app::Panel> {
        match self {
            Command::Slow => Some(app::Panel::SlowTools),
            Command::Fails => Some(app::Panel::FailedTools),
            Command::Advice => Some(app::Panel::Advice),
            Command::Mcp => Some(app::Panel::Mcp),
            Command::Trace { .. }
            | Command::Report { .. }
            | Command::Recap { .. }
            | Command::Prompts { .. }
            | Command::Sync { .. }
            | Command::Sql { .. }
            | Command::Serve { .. }
            | Command::Ui { .. } => None,
        }
    }
}

/// The flags of this run that a pane opened with `o` must carry, so it shows
/// the same thing: the interval, the stopped window, and a replayed file made
/// absolute, since the pane may not start in this directory.
fn forwarded_args(cli: &Cli) -> Vec<String> {
    let mut v = Vec::new();
    if cli.interval_ms != 1000 {
        v.extend(["--interval-ms".to_string(), cli.interval_ms.to_string()]);
    }
    if cli.stopped_window_min != 30 {
        v.extend(["--stopped-window-min".to_string(), cli.stopped_window_min.to_string()]);
    }
    if let Some(path) = &cli.replay {
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        v.extend(["--replay".to_string(), abs.to_string_lossy().into_owned()]);
    }
    if let Some(theme) = cli.theme.flag() {
        v.extend(["--theme".to_string(), theme.to_string()]);
    }
    v
}

/// Where frames come from: this machine, or a snapshot someone saved earlier.
enum Source {
    Live(Box<Collector>),
    Replay(Box<Snapshot>),
}

impl Source {
    fn collect(&mut self) -> Snapshot {
        match self {
            Source::Live(c) => c.collect(),
            // A replayed snapshot is one moment in time: re-serving it keeps
            // ages, durations and the trace axis stable while keys are pressed.
            Source::Replay(s) => (**s).clone(),
        }
    }
}

/// `--db`, or the store's default path.
fn store_path(db: Option<&std::path::Path>) -> Result<PathBuf> {
    match db {
        Some(p) => Ok(p.to_path_buf()),
        None => agent_top_store::default_path().context("no store path: set HOME, XDG_DATA_HOME or AGENT_TOP_DB, or pass --db"),
    }
}

fn history_store(db: Option<&std::path::Path>, no_store: bool) -> Result<report::HistoryStore> {
    // A store that exists but cannot be read is reported, and the report
    // falls back to the transcripts rather than failing.
    let path = if no_store { None } else { Some(store_path(db)?) };
    let reader = match path.as_deref().filter(|p| p.exists()) {
        Some(p) => match agent_top_store::Reader::open(p).and_then(|r| r.sessions()) {
            Ok(rows) => Some((p.to_path_buf(), rows)),
            Err(e) => {
                eprintln!("agent-top: not reading the local store: {e:#}");
                None
            }
        },
        None => None,
    };
    Ok(reader)
}

/// `agent-top sync`: fill the store and say what changed.
fn sync(since: &str, db: Option<&std::path::Path>, json: bool) -> Result<()> {
    let since = report::parse_since(since)?;
    let path = store_path(db)?;
    let mut store = agent_top_store::Store::open(&path)?;
    let stats = store.sync((since > std::time::UNIX_EPOCH).then_some(since))?;
    let sessions = store.session_count()?;
    if json {
        let failed: Vec<_> = stats.failed.iter().map(|(p, why)| serde_json::json!({ "path": p.to_string_lossy(), "error": why })).collect();
        let doc = serde_json::json!({
            "db": path.to_string_lossy(),
            "seen": stats.seen,
            "stored": stats.stored,
            "unchanged": stats.unchanged,
            "outside_window": stats.outside_window,
            "kept": stats.kept,
            "failed": failed,
            "sessions": sessions,
        });
        println!("{}", serde_json::to_string_pretty(&doc)?);
        return Ok(());
    }
    for (p, why) in &stats.failed {
        eprintln!("agent-top: could not read {}: {why}", p.display());
    }
    println!("{}", sync_line(&stats));
    println!("{} holds {sessions} sessions", path.display());
    Ok(())
}

/// `239 transcripts: 3 stored, 236 unchanged`, plus whatever else happened.
fn sync_line(stats: &agent_top_store::SyncStats) -> String {
    let mut line = format!("{} transcripts: {} stored, {} unchanged", stats.seen, stats.stored, stats.unchanged);
    for (n, what) in
        [(stats.outside_window, "outside the window"), (stats.kept, "kept (read as empty)"), (stats.failed.len() as u64, "failed")]
    {
        if n > 0 {
            line.push_str(&format!(", {n} {what}"));
        }
    }
    line
}

/// `agent-top serve`: sync every `interval` until the process is stopped.
/// A sync that fails is logged and retried at the next interval; a
/// transcript that cannot be read is logged the first time only.
fn serve(interval: Duration, db: Option<&std::path::Path>, listen: Option<&str>) -> Result<()> {
    let path = store_path(db)?;
    let mut store = agent_top_store::Store::open(&path)?;
    let now = || report::timestamp_utc(std::time::SystemTime::now());
    println!("{} syncing {} every {}s", now(), path.display(), interval.as_secs());
    if let Some(addr) = listen {
        listen::start(addr, path.clone())?;
        println!("{} receiving OTLP spans at http://{addr}/v1/traces", now());
    }
    let mut reported: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut first = true;
    loop {
        let started = Instant::now();
        match store.sync(None) {
            Ok(stats) => {
                let mut new_failure = false;
                for (p, why) in &stats.failed {
                    if reported.insert(p.clone()) {
                        new_failure = true;
                        eprintln!("{} could not read {}: {why}", now(), p.display());
                    }
                }
                if first || stats.stored > 0 || stats.kept > 0 || new_failure {
                    println!("{} {}", now(), sync_line(&stats));
                }
                first = false;
            }
            Err(e) => eprintln!("{} sync failed: {e:#}", now()),
        }
        std::thread::sleep(interval.saturating_sub(started.elapsed()));
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Some(shell) = cli.completions {
        let mut cmd = Cli::command();
        let name = cmd.get_name().to_string();
        clap_complete::generate(shell, &mut cmd, name, &mut std::io::stdout());
        return Ok(());
    }
    if cli.prices {
        print!("{}", format::price_table(agent_top_core::pricing::table()));
        return Ok(());
    }
    if cli.whats_new {
        print_whats_new();
        return Ok(());
    }
    if let Some(Command::Trace { session, format, output, endpoint }) = &cli.command {
        return export_trace(session, *format, output.as_deref(), endpoint.as_deref());
    }
    if let Some(Command::Prompts { since, by, json }) = &cli.command {
        let report = prompts::build(report::parse_since(since)?, *by);
        if *json {
            println!("{}", serde_json::to_string_pretty(&report.to_json())?);
        } else {
            print!("{}", report.to_plain());
        }
        return Ok(());
    }
    if let Some(Command::Recap { year, plain, demo, db, no_store }) = &cli.command {
        let year = year.unwrap_or_else(|| report::date_utc(std::time::SystemTime::now()).0 as u16);
        let store = if *demo { None } else { history_store(db.as_deref(), *no_store)? };
        return recap::run(year, *demo, *plain, store, cli.theme);
    }
    if let Some(Command::Report { since, by, json, db, no_store, energy }) = &cli.command {
        for w in &agent_top_core::pricing::table().warnings {
            eprintln!("agent-top: {w}");
        }
        let since = report::parse_since(since)?;
        let reader = history_store(db.as_deref(), *no_store)?;
        let hint = !no_store && reader.is_none();
        let rep = report::build(since, *by, reader, hint, *energy);
        let table = energy.then(agent_top_core::energy::table);
        for w in table.iter().flat_map(|t| &t.warnings) {
            eprintln!("agent-top: {w}");
        }
        match (json, table) {
            (true, t) => println!("{}", serde_json::to_string_pretty(&rep.to_json_with(t))?),
            (false, Some(t)) => print!("{}", rep.to_plain_energy(t)),
            (false, None) => print!("{}", rep.to_plain()),
        }
        return Ok(());
    }
    if let Some(Command::Sql { query, schema, db, json, csv }) = &cli.command {
        let reader = agent_top_store::Reader::open(&store_path(db.as_deref())?)?;
        if *schema {
            print!("{}", sql::schema(&reader.describe()?));
            return Ok(());
        }
        let result = reader.query(query.as_deref().unwrap_or_default())?;
        if *json {
            println!("{}", serde_json::to_string_pretty(&sql::to_json(&result))?);
        } else if *csv {
            print!("{}", sql::to_csv(&result));
        } else {
            print!("{}", sql::to_table(&result));
        }
        return Ok(());
    }
    if let Some(Command::Ui { addr, db }) = &cli.command {
        return web::run(addr, store_path(db.as_deref())?);
    }
    if let Some(Command::Serve { interval, db, listen }) = &cli.command {
        for w in &agent_top_core::pricing::table().warnings {
            eprintln!("agent-top: {w}");
        }
        return serve(Duration::from_secs(*interval), db.as_deref(), listen.as_deref());
    }
    if let Some(Command::Sync { since, db, json }) = &cli.command {
        for w in &agent_top_core::pricing::table().warnings {
            eprintln!("agent-top: {w}");
        }
        return sync(since, db.as_deref(), *json);
    }
    // A user's price file that could not be read is the difference between a
    // real cost and a wrong one, so say so rather than quietly using defaults.
    for w in &agent_top_core::pricing::table().warnings {
        eprintln!("agent-top: {w}");
    }
    let mut source = match &cli.replay {
        Some(path) => {
            let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
            let snap: Snapshot =
                serde_json::from_str(&text).with_context(|| format!("{} is not an agent-top --json snapshot", path.display()))?;
            Source::Replay(Box::new(snap))
        }
        None => {
            let opts = CollectorOptions { stopped_window: Duration::from_secs(cli.stopped_window_min * 60), ..Default::default() };
            Source::Live(Box::new(Collector::new(opts)))
        }
    };

    // A live first pass is thrown away so per-process CPU has an interval to
    // measure over; a replay has nothing to settle.
    let mut settled = || {
        if let Source::Live(_) = source {
            let _ = source.collect();
            std::thread::sleep(Duration::from_millis(250));
        }
        source.collect()
    };

    if cli.json {
        println!("{}", serde_json::to_string_pretty(&settled())?);
        return Ok(());
    }
    if cli.once {
        print!("{}", format::plain_table(&settled()));
        return Ok(());
    }

    let start = Start {
        interval: Duration::from_millis(cli.interval_ms.max(100)),
        pinned: cli.command.as_ref().and_then(Command::panel),
        forwarded: forwarded_args(&cli),
    };
    // Query before ratatui takes ownership of terminal input/raw mode. Plain
    // text, JSON, reports and shell completions never query the terminal.
    let theme = theme::Theme::detect(cli.theme);
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut source, &start, &theme);
    ratatui::restore();
    match result? {
        Exit::Quit => Ok(()),
        // The user pressed `u` in the update popup: run the installer in the
        // terminal they can see, then start again on the new binary.
        Exit::Upgrade(latest) => update::upgrade(&latest),
    }
}

/// Why the TUI loop ended.
enum Exit {
    Quit,
    Upgrade(String),
}

/// How the TUI was started.
struct Start {
    interval: Duration,
    /// A view subcommand's panel: the run fills the terminal with it and has
    /// no table to go back to.
    pinned: Option<app::Panel>,
    /// The flags a pane opened with `o` repeats.
    forwarded: Vec<String>,
}

fn run(terminal: &mut ratatui::DefaultTerminal, source: &mut Source, start: &Start, theme: &theme::Theme) -> Result<Exit> {
    let interval = start.interval;
    let mut app = app::App::new(source.collect());
    if let Some(p) = start.pinned {
        app.standalone = true;
        app.pin(p);
    }
    app.multiplexer = pane::Multiplexer::detect();
    // The update check runs only for a live session, not a replayed snapshot,
    // and is the one call agent-top makes on its own (a version lookup, no data
    // sent). See the update module.
    if matches!(source, Source::Live(_)) {
        app.update = update::start();
        app.update_dismissed = update::dismissed();
        app.installer = update::Installer::detect();
        app.maybe_prompt_update();
    }
    let mut last_tick = Instant::now();
    loop {
        terminal.draw(|f| ui::draw(f, &mut app, theme))?;
        let timeout = interval.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)?
            && let Event::Key(key) = event::read()?
        {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
            match key.code {
                KeyCode::Char('c') if ctrl => return Ok(Exit::Quit),
                // Every other key's quit/close decision lives in `on_key`,
                // testable there instead of on this real terminal loop.
                _ if app.on_key(key.code) => return Ok(Exit::Quit),
                _ => {}
            }
            if let Some(latest) = app.upgrade_requested.take() {
                return Ok(Exit::Upgrade(latest));
            }
            // `o`: open the panel in a pane of the multiplexer. The split
            // command returns at once, so it runs inline; the footer says
            // what happened either way.
            if let (Some(p), Some(mux)) = (app.open_requested.take(), app.multiplexer) {
                match pane::open(mux, &start.forwarded, p.command()) {
                    Ok(msg) | Err(msg) => app.notify(msg),
                }
            }
        }
        if last_tick.elapsed() >= interval {
            if !app.paused {
                app.update(source.collect());
            }
            last_tick = Instant::now();
        }
    }
}

fn export_trace(session: &str, format: trace::Format, output: Option<&std::path::Path>, endpoint: Option<&str>) -> Result<()> {
    if endpoint.is_some() && format != trace::Format::Otlp {
        anyhow::bail!("--endpoint posts OTLP; add --format otlp");
    }
    let src = trace::resolve(session)?;
    let summary = trace::read(&src)?;
    let doc = serde_json::to_string(&trace::render(&src, &summary, format))?;
    if let Some(url) = endpoint {
        let status = trace::post(url, &doc)?;
        eprintln!("agent-top: {url} accepted the trace ({status})");
    }
    let count = |k: agent_top_core::SpanKind| summary.spans.iter().filter(|s| s.kind == k).count();
    let open = summary.spans.iter().filter(|s| s.kind == agent_top_core::SpanKind::Tool && s.is_open()).count();
    let still_open = if open > 0 { format!(" ({open} never returned)") } else { String::new() };
    match output {
        Some(path) if path != std::path::Path::new("-") => {
            std::fs::write(path, doc).with_context(|| format!("writing {}", path.display()))?;
            eprintln!(
                "agent-top: wrote {} tool calls{still_open}, {} inferences, {} turns from the {} session to {}",
                count(agent_top_core::SpanKind::Tool),
                count(agent_top_core::SpanKind::Inference),
                count(agent_top_core::SpanKind::Turn),
                src.harness.label(),
                path.display()
            );
        }
        // Posted somewhere and no file asked for: the terminal need not get
        // the document too.
        None if endpoint.is_some() => {}
        _ => println!("{doc}"),
    }
    Ok(())
}
