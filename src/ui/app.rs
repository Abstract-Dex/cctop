//! The live screen's state and what each key does to it. Kept free of
//! terminal I/O so it can be tested directly.

use crate::snapshot::{Session, Snapshot, sort_recent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::time::{Duration, Instant};

/// Two clicks on one row within this long count as a double-click.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// What the main loop should do after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Quit,
    /// The snapshot settings changed (`a`); poll now.
    Repoll,
    /// Open this session (ADR-0006). `fork` is set for running sessions.
    Open {
        id: String,
        fork: bool,
    },
}

/// Orders the session table. `s` cycles through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Recent,
    Context,
    Output,
    Folder,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Sort::Recent => "recent",
            Sort::Context => "context %",
            Sort::Output => "output",
            Sort::Folder => "folder",
        }
    }

    fn next(self) -> Sort {
        match self {
            Sort::Recent => Sort::Context,
            Sort::Context => Sort::Output,
            Sort::Output => Sort::Folder,
            Sort::Folder => Sort::Recent,
        }
    }
}

pub struct App {
    /// The latest snapshot, unredacted: launching needs real folders.
    snapshot: Snapshot,
    /// What the screen shows: `snapshot`, redacted in privacy mode, sorted.
    view: Snapshot,
    /// Selection is kept by session id, so it survives re-sorts and refreshes.
    selected: Option<String>,
    pub sort: Sort,
    pub show_closed: bool,
    pub private: bool,
    /// Animation frame for the busy spinner.
    pub tick: usize,
    /// `/` filter text, matched against names and folders.
    pub filter: String,
    /// Whether closed sessions come from all history rather than `--since`.
    pub all_history: bool,
    /// "in the last 24h", for the empty-table message.
    pub since_label: String,
    /// False shows a "not signed in" hint in the header.
    pub signed_in: bool,
    /// The `?` overlay is open.
    pub help: bool,
    /// A one-line message shown in the footer until the next key.
    pub message: Option<String>,
    /// Table scroll offset, kept between frames so the table does not jump.
    pub table_offset: usize,
    /// Screen area of the table's data rows, for mapping mouse clicks.
    pub table_rows: ratatui::layout::Rect,
    /// The `/` filter input has focus: keys are text.
    pub editing_filter: bool,
    /// Enter was pressed on this running session; `f` forks it.
    fork_prompt: Option<String>,
    /// Row and time of the last click, to detect a double-click.
    last_click: Option<(usize, Instant)>,
}

impl App {
    pub fn new(snapshot: Snapshot) -> Self {
        let mut app = App {
            view: snapshot.clone(),
            snapshot,
            selected: None,
            sort: Sort::Recent,
            show_closed: true,
            private: false,
            tick: 0,
            filter: String::new(),
            all_history: false,
            since_label: "in the last 24h".to_string(),
            signed_in: true,
            help: false,
            message: None,
            table_offset: 0,
            table_rows: ratatui::layout::Rect::default(),
            editing_filter: false,
            fork_prompt: None,
            last_click: None,
        };
        app.rebuild();
        app
    }

    pub fn set_private(&mut self, private: bool) {
        self.private = private;
        self.rebuild();
    }

    pub fn set_snapshot(&mut self, snapshot: Snapshot) {
        self.snapshot = snapshot;
        self.rebuild();
    }

    /// The snapshot as displayed (redacted in privacy mode).
    pub fn view(&self) -> &Snapshot {
        &self.view
    }

    /// Sessions in the table, in display order.
    pub fn visible(&self) -> Vec<&Session> {
        let filter = self.filter.to_lowercase();
        let matches = |s: &Session| {
            filter.is_empty()
                || s.name.to_lowercase().contains(&filter)
                || s.folder
                    .as_deref()
                    .is_some_and(|f| f.to_lowercase().contains(&filter))
        };
        self.view
            .sessions
            .iter()
            .filter(|s| (self.show_closed || s.running) && matches(s))
            .collect()
    }

    pub fn selected_id(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected.as_deref()?;
        self.visible().iter().position(|s| s.id == id)
    }

    pub fn selected(&self) -> Option<&Session> {
        let id = self.selected.as_deref()?;
        self.visible().into_iter().find(|s| s.id == id)
    }

    /// The unredacted session, for launching.
    pub fn session(&self, id: &str) -> Option<&Session> {
        self.snapshot.sessions.iter().find(|s| s.id == id)
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(id) = self.fork_prompt.take() {
            // The prompt takes one key: `f` forks, anything else cancels.
            self.message = None;
            return match key.code {
                KeyCode::Char('f') => Action::Open { id, fork: true },
                KeyCode::Char('c') if ctrl => Action::Quit,
                _ => Action::None,
            };
        }
        if self.editing_filter {
            return self.on_filter_key(key);
        }
        self.message = None;
        if self.help {
            // Any key closes the overlay; q still quits.
            self.help = false;
            if !matches!(key.code, KeyCode::Char('q')) {
                return Action::None;
            }
        }
        match key.code {
            KeyCode::Char('c') if ctrl => return Action::Quit,
            KeyCode::Char('q') | KeyCode::Char('Q') => return Action::Quit,
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Home | KeyCode::Char('g') => self.move_selection(isize::MIN),
            KeyCode::End | KeyCode::Char('G') => self.move_selection(isize::MAX),
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::Char('s') => {
                self.sort = self.sort.next();
                self.rebuild();
            }
            KeyCode::Char('c') => {
                self.show_closed = !self.show_closed;
                self.rebuild();
            }
            KeyCode::Char('?') => self.help = true,
            KeyCode::Enter => return self.open_selected(),
            KeyCode::Char('/') => self.editing_filter = true,
            KeyCode::Esc => {
                self.filter.clear();
                self.rebuild();
            }
            KeyCode::Char('a') => {
                self.all_history = !self.all_history;
                return Action::Repoll;
            }
            KeyCode::Char('p') => {
                self.private = !self.private;
                self.rebuild();
            }
            _ => {}
        }
        Action::None
    }

    fn on_filter_key(&mut self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return Action::Quit;
            }
            KeyCode::Char(c) => self.filter.push(c),
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Enter => self.editing_filter = false,
            KeyCode::Esc => {
                self.filter.clear();
                self.editing_filter = false;
            }
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            _ => {}
        }
        self.rebuild();
        Action::None
    }

    /// Click selects a row, double-click opens it, the wheel moves the selection.
    pub fn on_mouse(&mut self, event: MouseEvent, now: Instant) -> Action {
        match event.kind {
            MouseEventKind::ScrollUp => self.move_selection(-1),
            MouseEventKind::ScrollDown => self.move_selection(1),
            MouseEventKind::Down(MouseButton::Left) => {
                let area = self.table_rows;
                let inside = event.column >= area.x
                    && event.column < area.x + area.width
                    && event.row >= area.y
                    && event.row < area.y + area.height;
                if !inside || self.fork_prompt.is_some() || self.help {
                    return Action::None;
                }
                let index = self.table_offset + (event.row - area.y) as usize;
                let Some(id) = self.visible().get(index).map(|s| s.id.clone()) else {
                    return Action::None;
                };
                self.message = None;
                self.selected = Some(id);
                let double = self.last_click.is_some_and(|(row, at)| {
                    row == index && now.duration_since(at) <= DOUBLE_CLICK
                });
                if double {
                    self.last_click = None;
                    return self.open_selected();
                }
                self.last_click = Some((index, now));
            }
            _ => {}
        }
        Action::None
    }

    /// Enter or double-click. A running session is never resumed directly
    /// (ADR-0006): show the fork prompt instead.
    fn open_selected(&mut self) -> Action {
        let Some(s) = self.selected() else {
            return Action::None;
        };
        let id = s.id.clone();
        if s.running {
            let pid = s.pid.map(|p| format!(" (pid {p})")).unwrap_or_default();
            self.message = Some(format!(
                "{} is running{pid}. f open a fork · esc cancel",
                s.name
            ));
            self.fork_prompt = Some(id);
            return Action::None;
        }
        Action::Open { id, fork: false }
    }

    /// Moves the selection by `delta` rows, clamped to the table.
    pub fn move_selection(&mut self, delta: isize) {
        let rows = self.visible();
        if rows.is_empty() {
            return;
        }
        let current = self.selected_index().unwrap_or(0) as isize;
        let last = rows.len() as isize - 1;
        let index = current.saturating_add(delta).clamp(0, last) as usize;
        self.selected = Some(rows[index].id.clone());
    }

    /// Recomputes the view after the snapshot or a display setting changed,
    /// then makes sure something sensible is selected.
    fn rebuild(&mut self) {
        let mut view = self.snapshot.clone();
        if self.private {
            view.redact();
        }
        sort(&mut view.sessions, self.sort);
        self.view = view;
        if self.selected_index().is_none() {
            self.selected = self.visible().first().map(|s| s.id.clone());
        }
    }
}

fn sort(sessions: &mut [Session], by: Sort) {
    // Start from the recent order so ties fall back to it.
    sort_recent(sessions);
    match by {
        Sort::Recent => {}
        Sort::Context => sessions.sort_by(|a, b| {
            b.running
                .cmp(&a.running)
                .then(b.context_fraction().total_cmp(&a.context_fraction()))
        }),
        Sort::Output => sessions.sort_by_key(|s| std::cmp::Reverse(s.all_output())),
        Sort::Folder => sessions.sort_by(|a, b| a.folder.cmp(&b.folder)),
    }
}
