mod sample;
mod ui;

use std::io::{self, IsTerminal};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

use sample::Sampler;
use ui::App;

const HELP: &str = "\
quadtop: CPU, memory, disk and network charts for a text screen

Usage: quadtop [--interval SECONDS]

  -i, --interval SECONDS  time between readings, 0.1 to 3600 (default 1)
  -h, --help              show this help
  -V, --version           show the version

Press q, Esc or Ctrl-C to quit.";

#[derive(Debug, PartialEq)]
enum Command {
    Run(Duration),
    Print(String),
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let mut interval = Duration::from_secs(1);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Print(HELP.into())),
            "-V" | "--version" => {
                return Ok(Command::Print(format!(
                    "quadtop {}",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            "-i" | "--interval" => args
                .next()
                .ok_or(format!("{arg} needs a number of seconds"))?,
            other => match other.strip_prefix("--interval=") {
                Some(value) => value.to_string(),
                None => return Err(format!("unknown option {other:?}; try --help")),
            },
        };
        interval = value
            .parse()
            .ok()
            .filter(|s| (0.1..=3600.0).contains(s))
            .map(Duration::from_secs_f64)
            .ok_or(format!(
                "interval must be from 0.1 to 3600 seconds, not {value:?}"
            ))?;
    }
    Ok(Command::Run(interval))
}

fn main() -> ExitCode {
    let interval = match parse_args(std::env::args().skip(1)) {
        Ok(Command::Run(interval)) => interval,
        Ok(Command::Print(text)) => {
            println!("{text}");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("quadtop: {message}");
            return ExitCode::from(2);
        }
    };
    if !io::stdout().is_terminal() {
        eprintln!("quadtop: needs a terminal (over SSH, use ssh -t)");
        return ExitCode::FAILURE;
    }
    let result = ratatui::try_init().and_then(|mut terminal| run(&mut terminal, interval));
    ratatui::restore();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("quadtop: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(terminal: &mut DefaultTerminal, interval: Duration) -> io::Result<()> {
    let mut app = App::new(std::env::var("TERM").is_ok_and(|term| term == "linux"));
    let mut sampler = Sampler::new()?;
    // A short first wait, so the screen isn't blank for a whole interval.
    let mut next = Instant::now() + interval.min(Duration::from_millis(250));
    loop {
        while event::poll(next.saturating_duration_since(Instant::now()))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        return Ok(());
                    }
                    _ => {}
                },
                Event::Resize(..) => {
                    terminal.draw(|frame| app.draw(frame))?;
                }
                _ => {}
            }
        }
        app.push(sampler.sample()?);
        terminal.draw(|frame| app.draw(frame))?;
        next = Instant::now() + interval;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Command, String> {
        parse_args(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn interval_defaults_to_one_second() {
        assert_eq!(parse(&[]), Ok(Command::Run(Duration::from_secs(1))));
    }

    #[test]
    fn interval_can_be_set_both_ways() {
        let half = Ok(Command::Run(Duration::from_millis(500)));
        assert_eq!(parse(&["--interval", "0.5"]), half);
        assert_eq!(parse(&["--interval=0.5"]), half);
    }

    #[test]
    fn bad_arguments_are_refused() {
        for bad in [
            &["--interval"][..],
            &["--interval", "0"],
            &["--interval", "-1"],
            &["--interval", "NaN"],
            &["--interval", "soon"],
            &["--colour"],
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }
}
