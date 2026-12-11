//! The live screen's state and what each key does to it. Kept free of
//! terminal I/O so it can be tested directly.

use crate::snapshot::{Session, Snapshot, sort_recent};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What the main loop should do after an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Quit,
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
        self.view
            .sessions
            .iter()
            .filter(|s| self.show_closed || s.running)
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

    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        self.message = None;
        if self.help {
            // Any key closes the overlay; q still quits.
            self.help = false;
            if !matches!(key.code, KeyCode::Char('q')) {
                return Action::None;
            }
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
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
            KeyCode::Char('p') => {
                self.private = !self.private;
                self.rebuild();
            }
            _ => {}
        }
        Action::None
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{Session, Snapshot};
    use crate::transcript::Usage;
    use crossterm::event::{KeyCode, KeyEvent};

    fn session(id: &str, running: bool, context: u64, last_active: u64) -> Session {
        Session {
            id: id.to_string(),
            name: id.to_string(),
            folder: Some(format!("/work/{id}")),
            status: if running { "idle" } else { "closed" }.to_string(),
            running,
            pid: running.then_some(100),
            entrypoint: None,
            version: None,
            model: None,
            context,
            context_window: 200_000,
            compacted: false,
            compactions: 0,
            last_turn: Usage::default(),
            history: vec![],
            api_calls: 1,
            totals: Usage::default(),
            subagents: 0,
            subagent_totals: Usage::default(),
            last_active,
        }
    }

    fn snapshot(sessions: Vec<Session>) -> Snapshot {
        Snapshot {
            generated_at: 1_000,
            config_dir: "/home/u/.claude".into(),
            config_found: true,
            sessions,
            unreadable_lines: 0,
        }
    }

    fn press(app: &mut App, code: KeyCode) -> Action {
        app.on_key(KeyEvent::from(code))
    }

    fn ids(app: &App) -> Vec<String> {
        app.visible().iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn selection_follows_the_session_across_resorts_and_refreshes() {
        let mut app = App::new(snapshot(vec![
            session("a", true, 10_000, 900),
            session("b", true, 150_000, 800),
            session("c", false, 50_000, 700),
        ]));
        assert_eq!(app.selected_id(), Some("a"));
        press(&mut app, KeyCode::Down);
        assert_eq!(app.selected_id(), Some("b"));

        press(&mut app, KeyCode::Char('s')); // sort by context %
        assert_eq!(ids(&app), ["b", "a", "c"]);
        assert_eq!(app.selected_id(), Some("b"));

        // A refresh where "b" became the most recent: still selected.
        app.set_snapshot(snapshot(vec![
            session("b", true, 160_000, 1_000),
            session("a", true, 10_000, 900),
            session("c", false, 50_000, 700),
        ]));
        assert_eq!(app.selected_id(), Some("b"));
    }

    #[test]
    fn selection_falls_back_to_the_first_row_when_its_session_goes_away() {
        let mut app = App::new(snapshot(vec![
            session("a", true, 1, 900),
            session("c", false, 1, 700),
        ]));
        press(&mut app, KeyCode::Char('j'));
        assert_eq!(app.selected_id(), Some("c"));
        press(&mut app, KeyCode::Char('c')); // hide closed
        assert_eq!(ids(&app), ["a"]);
        assert_eq!(app.selected_id(), Some("a"));
    }

    #[test]
    fn q_and_ctrl_c_quit() {
        let mut app = App::new(snapshot(vec![]));
        assert_eq!(press(&mut app, KeyCode::Char('q')), Action::Quit);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), crossterm::event::KeyModifiers::CONTROL);
        assert_eq!(app.on_key(ctrl_c), Action::Quit);
    }
}
