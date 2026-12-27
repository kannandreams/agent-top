//! `agent-top recap` reads the history once, then plays entirely from totals.

mod draw;

use crate::report;
use crate::theme::{Theme, ThemeChoice};
use agent_top_core::{TokenUsage, recap::Recap};
use anyhow::{Context, Result};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::io::{self, IsTerminal};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn run(year: u16, demo: bool, plain: bool, store: report::HistoryStore, choice: ThemeChoice) -> Result<()> {
    let mut data = Recap::new(year).context("year must be between 1970 and 9999")?;
    let interactive =
        !plain && io::stdout().is_terminal() && io::stdin().is_terminal() && !matches!(std::env::var("TERM").as_deref(), Ok("dumb"));
    if demo {
        example(&mut data);
    } else {
        if interactive {
            eprintln!("Reading available sessions for {year}…");
        }
        report::recap(&mut data, store);
    }
    let Some(story) = Story::new(data, demo) else {
        println!("No sessions found for {year} in the available history. Try another year or `agent-top recap --demo`.");
        return Ok(());
    };
    if !interactive || matches!(ratatui::crossterm::terminal::size(), Ok((w,h)) if w < draw::WIDTH || h < draw::HEIGHT) {
        print!("{}", story.plain());
        return Ok(());
    }
    let theme = Theme::detect(choice);
    let mut terminal = ratatui::init();
    let result = play(&mut terminal, &story, &theme);
    ratatui::restore();
    result
}

// Deterministic, intentionally incomplete history for recording the animation.
fn example(data: &mut Recap) {
    let mut seed = 2026_u32;
    let mut next = |limit| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % limit
    };
    for day in 39..358 {
        if next(10) < 3 || (170..182).contains(&day) {
            continue;
        }
        let at = data.start + Duration::from_secs(day * 86_400);
        for _ in 0..=next(3 + day as u32 / 35) {
            let harness = match next(20) {
                0..=9 => "claude",
                10..=15 => "codex",
                16..=18 => "gemini",
                _ => "opencode",
            };
            let usage = TokenUsage {
                input: next(130_000).into(),
                cache_read: next(480_000).into(),
                output: next(46_000).into(),
                ..Default::default()
            };
            data.add(at, harness, &usage, next(90).into(), false);
        }
    }
}

struct Story {
    data: Recap,
    demo: bool,
    dates: String,
    peak: String,
    ranking: Vec<(String, u64)>,
    months: [u64; 12],
    month_weeks: [u16; 12],
    monday_offset: usize,
}

impl Story {
    fn new(data: Recap, demo: bool) -> Option<Self> {
        let jan = (data.start.duration_since(UNIX_EPOCH).ok()?.as_secs() / 86_400) as i64;
        let date = |i: usize| {
            let (_, m, d) = report::civil_from_days(jan + i as i64);
            format!("{} {d}", MONTHS[m as usize - 1])
        };
        let first = data.days.iter().position(|&n| n > 0)?;
        let last = data.days.iter().rposition(|&n| n > 0)?;
        let dates = if first == last { date(first) } else { format!("{} – {}", date(first), date(last)) };
        let (day, count) = data.peak()?;
        let peak = format!("{} · {}", date(day), plural(count, "session"));
        // January 1, 1970 was a Thursday.
        let monday_offset = (jan as usize + 3) % 7;
        let mut months = [0; 12];
        let mut month_weeks = [0; 12];
        for (i, n) in data.days.iter().enumerate() {
            let (_, month, day) = report::civil_from_days(jan + i as i64);
            if day == 1 {
                month_weeks[month as usize - 1] = ((i + monday_offset) / 7) as u16;
            }
            months[month as usize - 1] += n;
        }
        // Telemetry can supply a custom harness name, including control characters.
        let mut ranking: Vec<_> = data.by_harness.iter().map(|(name, &n)| (name.replace(char::is_control, ""), n)).collect();
        ranking.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
        Some(Self { data, demo, dates, peak, ranking, months, month_weeks, monday_offset })
    }

    fn calls(&self) -> String {
        format!("{}{}", self.data.tool_calls, if self.data.tool_calls_lower_bound { "+" } else { "" })
    }

    fn plain(&self) -> String {
        let d = &self.data;
        let mut out = format!(
            "agent-top  ·  {} recap{}\nAvailable records only  ·  {}  ·  Last session activity (UTC)\n\n\
             {}  ·  {}  ·  Longest streak {}\nBusiest date  {}\n\n",
            d.year,
            if self.demo { "  ·  DEMO" } else { "" },
            self.dates,
            plural(d.sessions(), "session"),
            plural(d.active_days() as u64, "active day"),
            plural(d.longest_streak() as u64, "day"),
            self.peak
        );
        for (name, n) in &self.ranking {
            out.push_str(&format!("{name:<12} {:>16}\n", plural(*n, "session")));
        }
        out.push_str(&format!(
            "\n{} tokens  ·  {} tokens from cache  ·  {} output tokens  ·  {} tool calls\n",
            d.usage.total(),
            d.usage.cache_read,
            d.usage.output,
            self.calls()
        ));
        out
    }
}

fn plural(n: u64, unit: &str) -> String {
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

const DURATIONS: [f64; 5] = [4.5, 6.5, 5.0, 5.5, 3.5];
const LAST: usize = DURATIONS.len() - 1;

#[derive(Default)]
struct Playback {
    scene: usize,
    elapsed: f64,
    paused: bool,
}

impl Playback {
    fn playing(&self) -> bool {
        !self.paused && (self.scene != LAST || self.elapsed < DURATIONS[LAST])
    }

    fn advance(&mut self, dt: f64) {
        if self.playing() {
            self.elapsed += dt;
            if self.elapsed >= DURATIONS[self.scene] {
                self.seek(self.scene + 1);
            }
        }
    }

    fn seek(&mut self, scene: usize) {
        self.scene = scene.min(LAST);
        self.elapsed = if self.paused || scene > LAST { DURATIONS[self.scene] } else { 0.0 };
    }
}

fn play(terminal: &mut ratatui::DefaultTerminal, story: &Story, theme: &Theme) -> Result<()> {
    let mut p = Playback::default();
    let mut last = Instant::now();
    loop {
        terminal.draw(|f| draw::frame(f, story, &p, theme))?;
        let event = if !p.playing() || event::poll(Duration::from_millis(33))? { Some(event::read()?) } else { None };
        p.advance(last.elapsed().as_secs_f64());
        last = Instant::now();
        if let Some(Event::Key(key)) = event
            && key.kind == KeyEventKind::Press
        {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
                KeyCode::Char('r') => p = Playback::default(),
                KeyCode::Left => p.seek(p.scene.saturating_sub(1)),
                KeyCode::Right | KeyCode::Enter => p.seek(p.scene + 1),
                KeyCode::Char(' ') => p.paused = !p.paused,
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeMode;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn one_session_has_a_single_date_and_keeps_the_tool_call_floor() {
        assert!(Story::new(Recap::new(2026).unwrap(), false).is_none());
        let mut r = Recap::new(2026).unwrap();
        r.add(r.start, "claude", &TokenUsage::default(), 3, true);
        let story = Story::new(r, false).unwrap();
        assert_eq!(story.dates, "Jan 1");
        assert_eq!(story.monday_offset, 3);
        assert_eq!(story.months[0], 1);
        let plain = story.plain();
        assert!(plain.contains("1 session  ·  1 active day"));
        assert!(plain.contains("3+ tool calls"));
        assert!(!plain.contains('\x1b'));
    }

    #[test]
    fn playback_stops_on_the_summary_and_paused_seeking_shows_complete_charts() {
        let mut p = Playback::default();
        for length in DURATIONS {
            p.advance(length);
        }
        assert_eq!(p.scene, LAST);
        assert!(!p.playing());
        p.paused = true;
        p.seek(1);
        p.advance(60.0);
        assert_eq!((p.scene, p.elapsed), (1, DURATIONS[1]));
    }

    #[test]
    fn every_scene_renders_at_minimum_size_and_after_resize() {
        let mut data = Recap::new(2026).unwrap();
        example(&mut data);
        let story = Story::new(data, true).unwrap();
        let theme = Theme::new(ThemeMode::Light, false);
        for (w, h) in [(40, 12), (64, 22), (81, 25), (140, 45)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            for (scene, label) in ["Y E A R", "with recorded sessions", "claude", "million tokens", "YOUR 2026 RECAP"].iter().enumerate() {
                for elapsed in [0.45, 2.5, DURATIONS[scene]] {
                    let p = Playback { scene, elapsed, paused: false };
                    terminal.draw(|f| draw::frame(f, &story, &p, &theme)).unwrap();
                    let text: String = terminal.backend().buffer().content().iter().map(|cell| cell.symbol()).collect();
                    if w < draw::WIDTH {
                        assert!(text.contains("Recap needs"));
                    } else {
                        assert!(text.contains(label), "{text}");
                        assert!(text.contains("q quit"));
                    }
                }
            }
        }
    }
}
