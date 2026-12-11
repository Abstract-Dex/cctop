//! Snapshot tests of whole frames at 120×30 and 80×24, built from a fixed
//! snapshot so they do not depend on the clock or the machine.

use cctop::snapshot::{Session, Snapshot};
use cctop::transcript::Usage;
use cctop::ui::app::App;
use cctop::ui::render_text;
use crossterm::event::{KeyCode, KeyEvent};

const NOW: u64 = 1_796_889_600;

#[allow(clippy::too_many_arguments)]
fn session(
    id: &str,
    name: &str,
    status: &str,
    context: u64,
    output: u64,
    ago: u64,
    history: &[u64],
) -> Session {
    let running = status != "closed";
    Session {
        id: id.to_string(),
        name: name.to_string(),
        folder: Some(format!("/Users/example/code/{name}")),
        status: status.to_string(),
        running,
        pid: running.then_some(41234),
        entrypoint: running.then(|| "cli".to_string()),
        version: running.then(|| "2.1.345".to_string()),
        model: Some("claude-opus-5-5".to_string()),
        context,
        context_window: 200_000,
        compacted: false,
        compactions: 0,
        last_turn: Usage {
            input: 4,
            cache_write: 2_900,
            cache_read: context - 2_904,
            output: 500,
        },
        history: history.to_vec(),
        api_calls: 18,
        totals: Usage {
            input: 1_000,
            cache_write: 69_000,
            cache_read: 1_230_000,
            output,
        },
        subagents: 0,
        subagent_totals: Usage::default(),
        last_active: NOW - ago,
    }
}

fn mock_snapshot() -> Snapshot {
    let mut infra = session(
        "cccccccc-3333-4333-8333-333333333333",
        "infra",
        "idle",
        76_000,
        15_000,
        86_400,
        &[50_000, 60_000, 76_000],
    );
    infra.subagents = 3;
    infra.subagent_totals = Usage {
        input: 10,
        cache_write: 100,
        cache_read: 1_000,
        output: 12_000,
    };
    let mut compacted = session(
        "eeeeeeee-5555-4555-8555-555555555555",
        "big-migration",
        "closed",
        150_000,
        9_000,
        3 * 3_600,
        &[150_000],
    );
    compacted.compacted = true;
    compacted.compactions = 2;
    Snapshot {
        generated_at: NOW,
        config_dir: "/nonexistent-home/.claude".into(),
        config_found: true,
        sessions: vec![
            session(
                "aaaaaaaa-1111-4111-8111-111111111111",
                "fix-login",
                "busy",
                90_000,
                28_000,
                0,
                &[40_000, 45_000, 60_000, 62_000, 70_000, 90_000],
            ),
            session(
                "bbbbbbbb-2222-4222-8222-222222222222",
                "my-api",
                "busy",
                176_000,
                35_000,
                120,
                &[120_000, 140_000, 150_000, 160_000, 170_000, 176_000],
            ),
            infra,
            session(
                "dddddddd-4444-4444-8444-444444444444",
                "old-refactor",
                "closed",
                125_000,
                32_000,
                2 * 86_400,
                &[125_000; 6],
            ),
            compacted,
        ],
        unreadable_lines: 0,
    }
}

fn app() -> App {
    App::new(mock_snapshot())
}

#[test]
fn wide_frame() {
    insta::assert_snapshot!(render_text(&mut app(), 120, 30, "08:43:46"));
}

#[test]
fn frame_at_80x24() {
    insta::assert_snapshot!(render_text(&mut app(), 80, 24, "08:43:46"));
}

#[test]
fn privacy_mode_frame() {
    let mut app = app();
    app.on_key(KeyEvent::from(KeyCode::Char('p')));
    insta::assert_snapshot!(render_text(&mut app, 80, 24, "08:43:46"));
}

#[test]
fn help_overlay() {
    let mut app = app();
    app.on_key(KeyEvent::from(KeyCode::Char('?')));
    insta::assert_snapshot!(render_text(&mut app, 80, 24, "08:43:46"));
}

#[test]
fn empty_states() {
    let mut missing = App::new(Snapshot {
        config_found: false,
        sessions: vec![],
        ..mock_snapshot()
    });
    let text = render_text(&mut missing, 80, 24, "08:43:46");
    assert!(
        text.contains("Claude Code not found: no folder at /nonexistent-home/.claude"),
        "{text}"
    );

    let mut none = App::new(Snapshot {
        sessions: vec![],
        ..mock_snapshot()
    });
    none.signed_in = false;
    let text = render_text(&mut none, 80, 24, "08:43:46");
    assert!(text.contains("No sessions in the last 24h"), "{text}");
    assert!(text.contains("not signed in"), "{text}");
}
