//! The live screen's behaviour, driven through `App` without a terminal:
//! selection, sorting, filtering, opening and the mouse.

use cctop::snapshot::{Session, Snapshot};
use cctop::transcript::Usage;
use cctop::ui::app::{Action, App};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

#[test]
fn enter_opens_a_closed_session_and_offers_a_fork_for_a_running_one() {
    let mut app = App::new(snapshot(vec![
        session("a", true, 1, 900),
        session("c", false, 1, 700),
    ]));
    // Running: a prompt, no launch.
    assert_eq!(press(&mut app, KeyCode::Enter), Action::None);
    assert_eq!(
        app.message.as_deref(),
        Some("a is running (pid 100). f open a fork · esc cancel")
    );
    assert_eq!(press(&mut app, KeyCode::Esc), Action::None);
    assert_eq!(app.message, None);
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        press(&mut app, KeyCode::Char('f')),
        Action::Open {
            id: "a".into(),
            fork: true
        }
    );

    press(&mut app, KeyCode::Down);
    assert_eq!(
        press(&mut app, KeyCode::Enter),
        Action::Open {
            id: "c".into(),
            fork: false
        }
    );
}

#[test]
fn filter_matches_names_and_folders_and_esc_clears_it() {
    let mut app = App::new(snapshot(vec![
        session("api", true, 1, 900),
        session("web", true, 1, 800),
        session("docs", false, 1, 700),
    ]));
    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "WE");
    assert_eq!(ids(&app), ["web"]);
    assert_eq!(app.selected_id(), Some("web"));
    press(&mut app, KeyCode::Enter); // keep the filter, leave the input
    assert_eq!(ids(&app), ["web"]);
    assert_eq!(
        press(&mut app, KeyCode::Char('q')),
        Action::Quit,
        "keys work again"
    );

    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "q"); // while typing, q is text
    assert!(ids(&app).is_empty());
    press(&mut app, KeyCode::Esc);
    assert_eq!(ids(&app).len(), 3);

    press(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "/work/doc"); // folder match
    assert_eq!(ids(&app), ["docs"]);
}

#[test]
fn a_toggles_all_history_and_asks_for_a_new_poll() {
    let mut app = App::new(snapshot(vec![]));
    assert_eq!(press(&mut app, KeyCode::Char('a')), Action::Repoll);
    assert!(app.all_history);
    assert_eq!(press(&mut app, KeyCode::Char('a')), Action::Repoll);
    assert!(!app.all_history);
}

#[test]
fn click_selects_double_click_opens_and_scroll_moves() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use std::time::{Duration, Instant};
    let mut app = App::new(snapshot(vec![
        session("a", false, 1, 900),
        session("b", false, 1, 800),
        session("c", false, 1, 700),
    ]));
    app.table_rows = ratatui::layout::Rect {
        x: 2,
        y: 5,
        width: 70,
        height: 10,
    };
    let mouse = |kind, row| MouseEvent {
        kind,
        column: 10,
        row,
        modifiers: KeyModifiers::NONE,
    };
    let click = MouseEventKind::Down(MouseButton::Left);
    let t0 = Instant::now();

    assert_eq!(app.on_mouse(mouse(click, 7), t0), Action::None);
    assert_eq!(app.selected_id(), Some("c"));
    let later = t0 + Duration::from_millis(200);
    assert_eq!(
        app.on_mouse(mouse(click, 7), later),
        Action::Open {
            id: "c".into(),
            fork: false
        }
    );

    // Slow second click: just a select.
    app.on_mouse(mouse(click, 6), t0 + Duration::from_secs(2));
    assert_eq!(
        app.on_mouse(mouse(click, 6), t0 + Duration::from_secs(4)),
        Action::None
    );
    // Below the last row: ignored.
    app.on_mouse(mouse(click, 12), t0 + Duration::from_secs(6));
    assert_eq!(app.selected_id(), Some("b"));

    app.on_mouse(mouse(MouseEventKind::ScrollUp, 0), t0);
    assert_eq!(app.selected_id(), Some("a"));
}
