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
use crate::snapshot::{Options, Poller, epoch_secs};
use app::{Action, App};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::Terminal;
use ratatui::backend::{CrosstermBackend, TestBackend};
use std::io::Stdout;
use std::time::{Duration, Instant, SystemTime};

/// How often the busy spinner advances.
const SPINNER_FRAME: Duration = Duration::from_millis(100);

/// Everything the live screen needs from the command line.
pub struct Settings {
    pub opts: Options,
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
                _ => Action::None,
            };
            if action == Action::Quit {
                return Ok(());
            }
        }
        if Instant::now() >= next_poll {
            app.set_snapshot(poller.poll(&settings.opts));
            next_poll = Instant::now() + settings.interval;
        }
    }
}

/// Raw mode and the alternate screen.
fn enter() -> anyhow::Result<Term> {
    terminal::enable_raw_mode()?;
    crossterm::execute!(std::io::stdout(), EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(std::io::stdout()))?;
    terminal.hide_cursor()?;
    terminal.clear()?;
    Ok(terminal)
}

/// Undoes `enter`. Safe to call more than once; errors are ignored because
/// this also runs while panicking.
fn leave() {
    let _ = crossterm::execute!(
        std::io::stdout(),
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
