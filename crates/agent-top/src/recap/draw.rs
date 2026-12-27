//! One deterministic frame at a time. Positions are relative to a centred stage.

use super::{DURATIONS, LAST, MONTHS, Playback, Story, plural};
use crate::{format, theme::Theme};
use ratatui::{Frame, buffer::Buffer, layout::Rect, style::Style};

pub(super) const WIDTH: u16 = 64;
pub(super) const HEIGHT: u16 = 22;

pub(super) fn frame(f: &mut Frame, story: &Story, p: &Playback, theme: &Theme) {
    let area = f.area();
    let b = f.buffer_mut();
    b.set_style(area, theme.style());
    if area.width < WIDTH || area.height < HEIGHT {
        b.set_string(0, 0, "Recap needs 64 × 22   ·   q quit", theme.style());
        return;
    }
    let w = area.width.min(108);
    let h = area.height.min(36);
    let stage = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
    let mut screen = Screen { b, stage, theme, t: p.elapsed };
    screen.sky(p.scene);
    match p.scene {
        0 => screen.title(story),
        1 => screen.calendar(story),
        2 => screen.agents(story),
        3 => screen.tokens(story),
        _ => screen.summary(story),
    }
    screen.chrome(story, p);
}

struct Screen<'a> {
    b: &'a mut Buffer,
    stage: Rect,
    theme: &'a Theme,
    t: f64,
}

fn ease(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Screen<'_> {
    fn center(&mut self, dy: i16, text: &str, style: impl Into<Style>) {
        let x = self.stage.x + self.stage.width.saturating_sub(text.chars().count() as u16) / 2;
        self.b.set_string(x, self.stage.y + (self.stage.height / 2).saturating_add_signed(dy), text, style);
    }

    fn chrome(&mut self, s: &Story, p: &Playback) {
        let a = self.stage;
        let c = self.theme;
        let x = a.x + 2;
        let width = a.width - 4;
        self.b.set_string(x, a.y, "✦ agent-top", Style::from(c.mauve).bold());
        let tag = if s.demo { "  /  DEMO" } else { "" };
        self.b.set_string(x + 11, a.y, format!("  /  RECAP {}{tag}", s.data.year), c.dim);
        self.b.set_string(x + width - 7, a.y, format!("0{} / 05", p.scene + 1), Style::from(c.text).bold());
        for i in 0..5 {
            let left = width * i / 5;
            let right = width * (i + 1) / 5 - u16::from(i != 4);
            let fill = match (i as usize).cmp(&p.scene) {
                std::cmp::Ordering::Less => 1.0,
                std::cmp::Ordering::Equal => self.t / DURATIONS[p.scene],
                _ => 0.0,
            };
            for j in left..right {
                let color = if f64::from(j - left) < f64::from(right - left) * fill {
                    c.ramp_subagent.at(j as f64 / width as f64)
                } else {
                    c.track
                };
                self.b[(x + j, a.y + 1)].set_char('━').set_fg(color);
            }
        }
        let action = if p.paused { "space resume" } else { "space pause" };
        let keys = if p.scene == LAST && !p.playing() {
            "← back     r replay     q quit".to_string()
        } else {
            format!("← → skip     {action}     r replay     q quit")
        };
        self.center(((a.height - 1) / 2) as i16, &keys, c.dim);
    }

    fn title(&mut self, s: &Story) {
        let c = self.theme;
        self.center(-7, "Y O U R   Y E A R   I N   A G E N T S", Style::from(c.text).bold());
        self.digits(&s.data.year.to_string(), -5);
        if self.t > 0.65 {
            self.center(3, &format!("{}   ✦   {}", plural(s.data.sessions(), "session"), s.dates), Style::from(c.yellow).bold());
        }
        if self.t > 1.0 {
            self.center(4, "Available records only · Last session activity (UTC)", c.dim);
        }
    }

    fn calendar(&mut self, s: &Story) {
        let c = self.theme;
        let d = &s.data;
        self.center(-7, &format!("{} with recorded sessions", plural(d.active_days() as u64, "day")), Style::from(c.text).bold());
        let x = self.stage.x + self.stage.width / 2 - 25;
        let y = self.stage.y + self.stage.height / 2 - 4;
        for (i, label) in ["Mon", "", "Wed", "", "Fri", "", "Sun"].iter().enumerate() {
            self.b.set_string(x - 5, y + i as u16, *label, c.dim);
        }
        for (week, name) in s.month_weeks.iter().zip(MONTHS) {
            self.b.set_string(x + week, y - 1, name, c.dim);
        }
        let sweep = (self.t / 2.0).min(1.0) * 380.0;
        let peak = d.days.iter().max().copied().unwrap_or(1);
        for (i, &n) in d.days.iter().enumerate() {
            let offset = (s.monday_offset + i) as u16;
            let age = sweep - i as f64;
            let (symbol, color) = if age < 0.0 {
                ('·', c.track)
            } else if age < 7.0 {
                ('▌', c.yellow)
            } else if n == 0 {
                ('·', c.border)
            } else {
                let strength = n as f64 / peak as f64;
                let color = if n == peak { c.yellow } else { c.ramp_subagent.at(strength) };
                (if strength < 0.3 { '▪' } else { '■' }, color)
            };
            self.b[(x + offset / 7, y + offset % 7)].set_char(symbol).set_fg(color);
        }
        if self.t > 1.0 {
            self.center(4, &format!("Longest streak   {}", plural(d.longest_streak() as u64, "day")), Style::from(c.green).bold());
        }
        if self.t > 2.0 {
            self.center(5, &format!("Busiest date   {}", s.peak), Style::from(c.yellow).bold());
        }
        self.center(7, "· no record      ▪ fewer sessions      ■ more", c.dim);
    }

    fn agents(&mut self, s: &Story) {
        let c = self.theme;
        self.center(-7, "Y O U R   A G E N T S", Style::from(c.mauve).bold());
        let note = if s.ranking.len() > 5 { " · top five shown" } else { "" };
        self.center(-5, &format!("{} by harness{note}", plural(s.data.sessions(), "session")), Style::from(c.text).bold());
        let rows = s.ranking.len().min(5);
        let y = self.stage.y + self.stage.height / 2 + 1 - rows as u16;
        let x = self.stage.x + self.stage.width / 2 - 26;
        for (i, (name, count)) in s.ranking.iter().take(rows).enumerate() {
            let row = y + 2 * i as u16;
            let progress = ease((self.t - i as f64 * 0.17) / 1.5);
            let fill = (progress * 30.0 * *count as f64 / s.ranking[0].1 as f64).ceil() as u16;
            self.b.set_string(x, row, format::truncate(name, 10), Style::from(c.text).bold());
            for j in 0..30 {
                let (ch, fg) =
                    if j < fill { ('█', c.ramp_subagent.at((j as f64 / 30.0 + i as f64 * 0.13).min(1.0))) } else { ('─', c.track) };
                self.b[(x + 12 + j, row)].set_char(ch).set_fg(fg);
            }
            self.b.set_string(x + 43, row, format!("{count:>8}"), Style::from(c.yellow).bold());
        }
        if self.t > 1.5 {
            let (name, n) = &s.ranking[0];
            let share = *n as f64 * 100.0 / s.data.sessions() as f64;
            self.center(7, &format!("{} accounted for {share:.0}% of sessions", format::truncate(name, 12)), c.green);
        }
    }

    fn tokens(&mut self, s: &Story) {
        let c = self.theme;
        let usage = s.data.usage;
        self.center(-7, "R E C O R D E D   T O K E N S", Style::from(c.text).bold());
        let n = usage.total();
        let (unit, scale) = if n >= 1_000_000_000 {
            ("billion", 1e9)
        } else if n >= 1_000_000 {
            ("million", 1e6)
        } else if n >= 10_000 {
            ("thousand", 1e3)
        } else {
            ("", 1.0)
        };
        let value = n as f64 * ease(self.t / 1.65) / scale;
        let number = if scale == 1.0 || value >= 1000.0 { format!("{value:.0}") } else { format!("{value:.1}") };
        self.digits(&number, -5);
        self.center(2, format!("{unit} tokens").trim(), Style::from(c.mauve).bold());
        if self.t > 1.65 {
            self.center(
                4,
                &format!("{} tokens from cache   ·   {} output tokens", format::tokens(usage.cache_read), format::tokens(usage.output)),
                c.text,
            );
            self.center(5, &format!("{} tool calls", s.calls()), Style::from(c.yellow).bold());
        }
    }

    fn summary(&mut self, s: &Story) {
        let c = self.theme;
        let d = &s.data;
        self.center(-7, &format!("✦   YOUR {} RECAP   ✦", d.year), Style::from(c.yellow).bold());
        self.center(
            -5,
            &format!("{}   /   {}", plural(d.sessions(), "session"), plural(d.active_days() as u64, "active day")),
            Style::from(c.text).bold(),
        );
        let x = self.stage.x + self.stage.width / 2 - 24;
        let y = self.stage.y + self.stage.height / 2 + 1;
        let max = s.months.iter().max().copied().unwrap_or(1);
        for (i, &n) in s.months.iter().enumerate() {
            let height = (ease(self.t - i as f64 * 0.06) * n as f64 / max as f64 * 32.0).ceil() as usize;
            let color = c.ramp_subagent.at(i as f64 / 11.0);
            let col = x + i as u16 * 4;
            for j in 0..4 {
                let ch = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][height.saturating_sub(j * 8).min(8)];
                self.b.set_string(col, y - 1 - j as u16, ch.to_string().repeat(3), color);
            }
            self.b.set_string(col, y, MONTHS[i], if n == 0 { c.border } else { c.dim });
        }
        self.center(3, &format!("{} tokens   ·   {} tool calls", format::tokens(d.usage.total()), s.calls()), Style::from(c.green).bold());
        self.center(
            4,
            &format!(
                "{} in a row   ·   {}  /  {}",
                plural(d.longest_streak() as u64, "day"),
                format::truncate(&s.ranking[0].0, 10),
                plural(s.ranking[0].1, "session")
            ),
            c.text,
        );
        self.center(6, &format!("Available records only   /   {}", s.dates), c.dim);
        self.center(7, "Sessions by last activity (UTC)", c.dim);
    }

    // A diagonal sweep assembles the seven-row type, then glints across it.
    fn digits(&mut self, number: &str, dy: i16) {
        const DIGITS: [[u8; 7]; 10] = [
            [14, 17, 17, 17, 17, 17, 14],
            [4, 12, 4, 4, 4, 4, 14],
            [14, 17, 1, 2, 4, 8, 31],
            [30, 1, 1, 14, 1, 1, 30],
            [2, 6, 10, 18, 31, 2, 2],
            [31, 16, 16, 30, 1, 1, 30],
            [14, 16, 16, 30, 17, 17, 14],
            [31, 1, 2, 4, 8, 8, 8],
            [14, 17, 17, 14, 17, 17, 14],
            [14, 17, 17, 15, 1, 1, 14],
        ];
        let width = number.bytes().map(|b| if b == b'.' { 4 } else { 12 }).sum::<u16>() - 2;
        if width > self.stage.width {
            self.center(-2, number, Style::from(self.theme.mauve).bold());
            return;
        }
        let x = self.stage.x + (self.stage.width - width) / 2;
        let y = self.stage.y + (self.stage.height / 2).saturating_add_signed(dy);
        let mut left = 0;
        for byte in number.bytes() {
            let dot = byte == b'.';
            let shape = if dot { [0, 0, 0, 0, 0, 0, 16] } else { DIGITS[(byte - b'0') as usize] };
            for (row, bits) in shape.into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) == 0 {
                        continue;
                    }
                    let u = left + col * 2;
                    let age = self.t * 1.6 - (u as f64 + 2.0 * row as f64) / 64.0;
                    if age < -0.12 {
                        continue;
                    }
                    let color = self.theme.ramp_subagent.at(0.5 + 0.5 * (u as f64 * 0.053 + row as f64 * 0.20 - self.t * 1.2).cos());
                    let (text, fg) = if age < 0.0 {
                        ("░░", self.theme.blue)
                    } else if age.rem_euclid(3.8) < 0.16 {
                        ("██", self.theme.yellow)
                    } else {
                        ("██", color)
                    };
                    self.b.set_string(x + u, y + row as u16, text, fg);
                }
            }
            left += if dot { 4 } else { 12 };
        }
    }

    fn sky(&mut self, scene: usize) {
        let a = self.stage;
        let c = self.theme;
        let mid = a.x + a.width / 2;
        let cy = a.y + a.height / 2;
        for i in 0..(u32::from(a.width) * u32::from(a.height) / 23) {
            let seed = (i + 1).wrapping_mul(2654435761);
            let x = a.x + (seed >> 16) as u16 % a.width;
            let y = a.y + 2 + seed as u16 % (a.height - 3);
            if x.abs_diff(mid) < 33 && y.abs_diff(cy) < 9 {
                continue;
            }
            let glow = (self.t * 2.1 + i as f64).cos();
            let (ch, fg) = if glow > 0.97 {
                ('✦', c.mauve)
            } else if glow > 0.7 {
                ('+', c.blue)
            } else {
                ('·', c.track)
            };
            self.b[(x, y)].set_char(ch).set_fg(fg);
        }
        if matches!(scene, 0 | 3) {
            self.waves();
        }
        if scene == LAST {
            for (side, delay, color) in [(-1, 0.0, c.peach), (1, 0.42, c.green), (-1, 1.15, c.mauve), (1, 1.6, c.yellow)] {
                let age = self.t - delay;
                if !(0.0..1.6).contains(&age) {
                    continue;
                }
                let radius = 0.37 * (a.width as f64 - 54.0) * ease(age / 1.6);
                for j in 0..22 {
                    let angle = std::f64::consts::TAU * j as f64 / 22.0;
                    let dx = side * (a.width as i16 / 4 + 13) + (radius * angle.cos()) as i16;
                    let dy = (radius * 0.45 * angle.sin() + 3.0 * age * age - 5.0) as i16;
                    let x = mid.saturating_add_signed(dx);
                    let y = cy.saturating_add_signed(dy);
                    if x.abs_diff(mid) > 26 && x >= a.x && x < a.right() && y > a.y + 1 && y < a.bottom() - 1 {
                        self.b[(x, y)].set_char(if age < 0.7 { '✧' } else { '·' }).set_fg(color);
                    }
                }
            }
        }
    }

    // Two by four dots per cell keep the moving waves smooth at terminal resolution.
    fn waves(&mut self) {
        let a = self.stage;
        let bottom = a.bottom() - 2;
        let room = (a.height / 2 - 8) as f64;
        for x in 0..a.width {
            let u = x as f64 / a.width as f64;
            let edge = ((x.abs_diff(a.width / 2) as f64 - 21.0) / (a.width as f64 / 2.0 - 21.0)).max(0.0);
            let mut dots = [0u8; 24];
            for col in 0..2 {
                let phase = (x as f64 + col as f64 * 0.5) * 0.10;
                for i in 0..9 {
                    let k = i as f64 * 0.16;
                    let wave = (phase + self.t * 1.7 + k).sin() * 0.22 + (phase * 1.83 - self.t - k * 1.5).cos() * 0.14;
                    let y = ((0.46 + wave + k * 0.08) * (room + edge * 5.0) * 4.0) as usize;
                    dots[y / 4] |= [[1, 2, 4, 64], [8, 16, 32, 128]][col][y % 4];
                }
            }
            for (j, mask) in dots.into_iter().enumerate().filter(|&(_, m)| m != 0) {
                let color = self.theme.ramp_subagent.at(0.5 + 0.5 * (u * 5.0 + self.t - 0.2 * j as f64).sin());
                self.b[(a.x + x, bottom - j as u16)].set_char(char::from_u32(0x2800 + u32::from(mask)).unwrap_or('·')).set_fg(color);
            }
        }
    }
}
