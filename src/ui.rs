//! Draws the four charts.

use std::collections::VecDeque;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Widget};

use crate::sample::Sample;

/// More columns than any terminal is likely to have.
const HISTORY: usize = 1024;

/// Bar tops from empty to full. The Linux console's built-in font has only the half block.
const CONSOLE_BARS: &[&str] = &[" ", "▄", "█"];
const FINE_BARS: &[&str] = &[" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

#[derive(Default)]
pub struct Series(VecDeque<f64>);

impl Series {
    fn push(&mut self, value: f64) {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(value);
    }

    /// The newest values that fit in `width` columns, newest first.
    fn recent(&self, width: usize) -> impl Iterator<Item = f64> + '_ {
        self.0.iter().rev().take(width).copied()
    }
}

pub struct App {
    bars: &'static [&'static str],
    latest: Sample,
    cpu: Series,
    memory: Series,
    disk_read: Series,
    disk_write: Series,
    net_down: Series,
    net_up: Series,
}

impl App {
    /// `plain_console` picks bars the Linux text console can draw.
    pub fn new(plain_console: bool) -> Self {
        Self {
            bars: if plain_console {
                CONSOLE_BARS
            } else {
                FINE_BARS
            },
            latest: Sample::default(),
            cpu: Series::default(),
            memory: Series::default(),
            disk_read: Series::default(),
            disk_write: Series::default(),
            net_down: Series::default(),
            net_up: Series::default(),
        }
    }

    pub fn push(&mut self, sample: Sample) {
        self.cpu.push(sample.cpu_percent);
        self.memory
            .push(percent(sample.memory.used, sample.memory.total));
        self.disk_read.push(sample.disk_read);
        self.disk_write.push(sample.disk_write);
        self.net_down.push(sample.net_down);
        self.net_up.push(sample.net_up);
        self.latest = sample;
    }

    pub fn draw(&self, frame: &mut Frame) {
        let [cpu, memory, disk, network] = panels(frame.area());
        let s = &self.latest;
        let buf = frame.buffer_mut();

        let inner = panel(
            buf,
            cpu,
            format!("CPU {:.0}%", s.cpu_percent),
            format!("{} cores, load {}", s.cores, s.load),
        );
        self.level_chart(buf, inner, &self.cpu);

        let m = &s.memory;
        let swap = if m.swap_total == 0 {
            "no swap".to_string()
        } else {
            format!("swap {:.0}%", percent(m.swap_used, m.swap_total))
        };
        let inner = panel(
            buf,
            memory,
            format!(
                "Memory {:.0}%  {} of {}",
                percent(m.used, m.total),
                bytes(m.used as f64),
                bytes(m.total as f64)
            ),
            swap,
        );
        self.level_chart(buf, inner, &self.memory);

        let usage: Vec<String> = s
            .filesystems
            .iter()
            // df rounds up too.
            .map(|f| format!("{} {:.0}%", f.mount, f.used_percent.ceil()))
            .collect();
        let inner = panel(buf, disk, "Disk".into(), usage.join("  "));
        self.rate_charts(
            buf,
            inner,
            ("read", &self.disk_read, Color::Cyan),
            ("write", &self.disk_write, Color::Magenta),
        );

        let inner = panel(buf, network, "Network".into(), s.interfaces.join("  "));
        self.rate_charts(
            buf,
            inner,
            ("down", &self.net_down, Color::Cyan),
            ("up", &self.net_up, Color::Magenta),
        );
    }

    /// A 0-100% chart, coloured by how high each bar is.
    fn level_chart(&self, buf: &mut Buffer, area: Rect, series: &Series) {
        bars(buf, area, series, 100.0, self.bars, |v| match v {
            v if v >= 90.0 => Color::Red,
            v if v >= 70.0 => Color::Yellow,
            _ => Color::Green,
        });
    }

    /// Two charts side by side, each scaled to the highest value it is showing.
    fn rate_charts(
        &self,
        buf: &mut Buffer,
        area: Rect,
        left: (&str, &Series, Color),
        right: (&str, &Series, Color),
    ) {
        let halves = Layout::horizontal([Constraint::Fill(1), Constraint::Fill(1)]).spacing(1);
        let areas: [Rect; 2] = halves.areas(area);
        for (area, (name, series, colour)) in areas.into_iter().zip([left, right]) {
            let [label, chart] =
                Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
            let now = series.recent(1).next().unwrap_or(0.0);
            let peak = series.recent(chart.width as usize).fold(0.0, f64::max);
            let current = format!("{name} {}/s", bytes(now));
            let peak_text = format!("peak {}/s", bytes(peak));
            // Leave the peak out rather than cut it short.
            if current.len() + 2 + peak_text.len() <= label.width as usize {
                Line::from(peak_text).right_aligned().render(label, buf);
            }
            Line::from(current.fg(colour).bold()).render(label, buf);
            bars(buf, chart, series, peak, self.bars, |_| colour);
        }
    }
}

/// Two by two, or a single column when the terminal is narrow.
fn panels(area: Rect) -> [Rect; 4] {
    let half = [Constraint::Fill(1), Constraint::Fill(1)];
    if area.width < 70 {
        return Layout::vertical([Constraint::Fill(1); 4]).areas(area);
    }
    let [top, bottom] = Layout::vertical(half).areas(area);
    let [a, b] = Layout::horizontal(half).areas(top);
    let [c, d] = Layout::horizontal(half).areas(bottom);
    [a, b, c, d]
}

/// Draws a titled box and returns the space inside it.
fn panel(buf: &mut Buffer, area: Rect, title: String, footer: String) -> Rect {
    let mut block = Block::bordered().title(format!(" {title} ").bold());
    if !footer.is_empty() {
        block = block.title_bottom(format!(" {footer} "));
    }
    let inner = block.inner(area);
    block.render(area, buf);
    inner
}

/// One column per reading, newest on the right.
fn bars(
    buf: &mut Buffer,
    area: Rect,
    series: &Series,
    max: f64,
    symbols: &[&str],
    colour: impl Fn(f64) -> Color,
) {
    if area.is_empty() || max <= 0.0 {
        return;
    }
    let steps = symbols.len() - 1;
    let full = area.height as usize * steps;
    for (value, x) in series
        .recent(area.width as usize)
        .zip((area.left()..area.right()).rev())
    {
        let mut height = ((value / max).clamp(0.0, 1.0) * full as f64).round() as usize;
        if value > 0.0 {
            // Any activity at all should be visible.
            height = height.max(1);
        }
        for y in (area.top()..area.bottom()).rev() {
            if height == 0 {
                break;
            }
            let step = height.min(steps);
            buf[(x, y)]
                .set_symbol(symbols[step])
                .set_style(Style::new().fg(colour(value)));
            height -= step;
        }
    }
}

fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        100.0 * part as f64 / whole as f64
    }
}

/// 1536 -> "1.5 KB". Uses 1024s, like free -h and df -h.
fn bytes(value: f64) -> String {
    let mut value = value;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        // 1023.5 and up would print as "1024".
        if value < 1023.5 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    if unit == "B" || value >= 99.95 {
        format!("{value:.0} {unit}")
    } else {
        format!("{value:.1} {unit}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample::{Filesystem, Memory};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn sample() -> Sample {
        Sample {
            cpu_percent: 50.0,
            cores: 8,
            load: "0.80".into(),
            memory: Memory {
                total: 16 << 30,
                used: 4 << 30,
                swap_total: 0,
                swap_used: 0,
            },
            disk_read: 1536.0,
            disk_write: 0.0,
            filesystems: vec![Filesystem {
                mount: "/".into(),
                used_percent: 64.0,
            }],
            net_down: 2048.0,
            net_up: 10.0,
            interfaces: vec!["enp14s0".into()],
        }
    }

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| app.draw(f)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn shows_all_four_panels_wide_and_narrow() {
        let mut app = App::new(false);
        app.push(sample());
        for (w, h) in [(100, 30), (50, 40)] {
            let text = screen(&app, w, h);
            for expected in [
                "CPU 50%",
                "8 cores, load 0.80",
                "Memory 25%",
                "4.0 GB of 16.0 GB",
                "no swap",
                "read 1.5 KB/s",
                "/ 64%",
                "down 2.0 KB/s",
                "enp14s0",
            ] {
                assert!(text.contains(expected), "missing {expected:?} in\n{text}");
            }
        }
    }

    #[test]
    fn peak_is_shown_whole_or_not_at_all() {
        let mut app = App::new(false);
        app.push(sample());
        assert!(screen(&app, 120, 30).contains("peak 1.5 KB/s"));
        assert!(!screen(&app, 80, 24).contains("peak"));
    }

    #[test]
    fn tiny_terminals_do_not_panic() {
        let mut app = App::new(false);
        app.push(sample());
        for w in 1..12 {
            for h in 1..12 {
                screen(&app, w, h);
            }
        }
    }

    #[test]
    fn console_mode_only_uses_characters_in_the_console_font() {
        let mut app = App::new(true);
        for i in 0..100 {
            app.push(Sample {
                cpu_percent: i as f64,
                net_down: i as f64,
                ..sample()
            });
        }
        let text = screen(&app, 100, 30);
        let odd: Vec<char> = text
            .chars()
            .filter(|c| !c.is_ascii() && !"─│┌┐└┘▄█".contains(*c))
            .collect();
        assert!(odd.is_empty(), "{odd:?}");
    }

    #[test]
    fn bars_grow_from_the_bottom_right() {
        let mut series = Series::default();
        series.push(100.0);
        series.push(50.0);
        let area = Rect::new(0, 0, 3, 2);
        let mut buf = Buffer::empty(area);
        bars(&mut buf, area, &series, 100.0, FINE_BARS, |_| Color::Green);
        let rows: Vec<String> = (0..2)
            .map(|y| (0..3).map(|x| buf[(x, y)].symbol()).collect())
            .collect();
        assert_eq!(rows, [" █ ", " ██"]);
    }

    #[test]
    fn history_is_bounded() {
        let mut series = Series::default();
        for i in 0..HISTORY + 5 {
            series.push(i as f64);
        }
        assert_eq!(series.0.len(), HISTORY);
        assert_eq!(series.recent(1).next(), Some((HISTORY + 4) as f64));
    }

    #[test]
    fn bytes_are_readable() {
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(1536.0), "1.5 KB");
        assert_eq!(bytes(1023.9), "1.0 KB");
        assert_eq!(bytes(500.0 * 1024.0 * 1024.0), "500 MB");
    }
}
