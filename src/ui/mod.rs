//! The live screen: a ratatui app polling the snapshot on a timer (ADR-0003).
//!
//! One loop, no threads: wait for a key or the next tick, refresh the snapshot
//! every `--interval`, redraw. The terminal is restored on quit, on error and
//! on panic.

pub mod app;
mod detail;
pub mod draw;
mod footer;
mod style;
mod table;

use crate::format;
use crate::launch::{self, Environment, OpenIn, Target};
use crate::snapshot::{Options, Poller, epoch_secs};
use app::{Action, App};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::{CrosstermBackend, TestBackend};
use std::io::Stdout;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

/// How often the busy spinner advances.
const SPINNER_FRAME: Duration = Duration::from_millis(100);

/// Everything the live screen needs from the command line.
pub struct Settings {
    /// How to poll. `since` is the `--since` value; `a` switches to all history.
    pub opts: Options,
    pub open_in: OpenIn,
    pub interval: Duration,
    pub private: bool,
    pub signed_in: bool,
    pub since_label: String,
}

type Term = Terminal<CrosstermBackend<Stdout>>;

pub fn run(settings: Settings) -> anyhow::Result<()> {
    let mut poller = Poller::new();
    let mut app = App::new(poller.poll(&settings.opts));
    app.set_private(settings.private);
    app.signed_in = settings.signed_in;
    app.since_label = settings.since_label.clone();

    install_panic_hook();
    let mut terminal = enter()?;
    let result = main_loop(&mut terminal, &mut app, &mut poller, &settings);
    leave();
    result
}

fn main_loop(
    terminal: &mut Term,
    app: &mut App,
    poller: &mut Poller,
    settings: &Settings,
) -> anyhow::Result<()> {
    let started = Instant::now();
    let mut next_poll = Instant::now() + settings.interval;
    let opts = |app: &App| Options {
        since: if app.all_history {
            None
        } else {
            settings.opts.since
        },
        ..settings.opts.clone()
    };
    loop {
        app.tick = (started.elapsed().as_millis() / SPINNER_FRAME.as_millis()) as usize;
        let clock = format::clock(epoch_secs(SystemTime::now()));
        terminal.draw(|frame| draw::draw(frame, app, &clock))?;

        // Wake for the spinner only while something is busy; otherwise once a
        // second for the clock. This keeps idle CPU near zero.
        let busy = app.view().running().any(|s| s.status == "busy");
        let tick = if busy {
            SPINNER_FRAME
        } else {
            Duration::from_secs(1)
        };
        let timeout = next_poll
            .saturating_duration_since(Instant::now())
            .min(tick);
        if event::poll(timeout)? {
            let action = match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key),
                Event::Mouse(mouse) => app.on_mouse(mouse, Instant::now()),
                _ => Action::None,
            };
            match action {
                Action::None => {}
                Action::Quit => return Ok(()),
                Action::Repoll => next_poll = Instant::now(),
                Action::Open { id, fork } => {
                    app.message = Some(open(terminal, app, settings, &id, fork)?);
                    next_poll = Instant::now();
                }
            }
        }
        if Instant::now() >= next_poll {
            app.set_snapshot(poller.poll(&opts(app)));
            next_poll = Instant::now() + settings.interval;
        }
    }
}

/// Opens a session and returns the status line to show. Only errors that
/// leave the terminal unusable are returned as `Err`.
fn open(
    terminal: &mut Term,
    app: &App,
    settings: &Settings,
    id: &str,
    fork: bool,
) -> anyhow::Result<String> {
    let Some(session) = app.session(id) else {
        return Ok("That session is gone".to_string());
    };
    let Some(folder) = session.folder.clone() else {
        return Ok("This session's folder is unknown".to_string());
    };
    // The displayed name: redacted in privacy mode, also for the tmux window.
    let name = app
        .view()
        .sessions
        .iter()
        .find(|s| s.id == id)
        .map_or(id, |s| &s.name)
        .to_string();
    let launcher = launch::pick(settings.open_in, &Environment::current());
    let target = Target {
        id,
        folder: Path::new(&folder),
        name: &name,
        fork,
    };
    let plan = match launch::plan(launcher, &target) {
        Ok(plan) => plan,
        Err(message) => return Ok(message),
    };
    let what = if fork {
        format!("a fork of {name}")
    } else {
        name.clone()
    };
    if plan.foreground {
        // `here`: hand the terminal to claude, take it back when it exits.
        leave();
        let result = launch::start(&plan);
        enter_modes()?;
        terminal.clear()?;
        return Ok(match result {
            Ok(()) => format!("Back from {what}"),
            Err(message) => message,
        });
    }
    Ok(match launch::start(&plan) {
        Ok(()) => format!("Opened {what} {}", launcher.place()),
        Err(message) => message,
    })
}

/// Raw mode, the alternate screen and mouse capture.
fn enter() -> anyhow::Result<Term> {
    enter_modes()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(std::io::stdout()))?;
    terminal.hide_cursor()?;
    terminal.clear()?;
    Ok(terminal)
}

fn enter_modes() -> anyhow::Result<()> {
    terminal::enable_raw_mode()?;
    crossterm::execute!(std::io::stdout(), EnterAlternateScreen, EnableMouseCapture)?;
    Ok(())
}

/// Undoes `enter`. Safe to call more than once; errors are ignored because
/// this also runs while panicking.
fn leave() {
    let _ = crossterm::execute!(
        std::io::stdout(),
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    );
    let _ = terminal::disable_raw_mode();
}

/// Restores the terminal before the panic message prints, so it is readable
/// and the shell is usable afterwards.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave();
        previous(info);
    }));
}

/// Renders one frame to plain text, without colours. Used by the snapshot
/// tests and the privacy test, so they see exactly what the screen shows.
pub fn render_text(app: &mut App, width: u16, height: u16, clock: &str) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test backend");
    terminal
        .draw(|frame| draw::draw(frame, app, clock))
        .expect("draw to test backend");
    let buffer = terminal.backend().buffer();
    let mut text = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            text.push_str(buffer[(x, y)].symbol());
        }
        text.truncate(text.trim_end().len());
        text.push('\n');
    }
    text
}
