//! The privacy test (ADR-0002). The fixtures plant marker strings in message
//! content, tool inputs, `~/.claude.json`, `.credentials.json`, `history.jsonl`,
//! `remote/`, a registry `.key` file and an unknown registry field. None may
//! appear in any output, in normal or privacy mode.

mod common;
use common::*;

/// Every one-shot output path, in both modes, with all history included.
const OUTPUTS: &[&[&str]] = &[
    &["--json"],
    &["list"],
    &["doctor"],
    &["--json", "--private"],
    &["list", "--private"],
    &["doctor", "--private"],
];

fn assert_clean(label: &str, text: &str) {
    for marker in MARKERS {
        assert!(!text.contains(marker), "{label} leaked {marker:?}:\n{text}");
    }
}

#[test]
fn no_marker_appears_in_any_command_output() {
    let f = fixture();
    for args in OUTPUTS {
        let mut args = args.to_vec();
        args.extend(["--since", "all"]);
        let out = f.run(&args);
        assert_clean(
            &format!("{args:?} stdout"),
            &String::from_utf8_lossy(&out.stdout),
        );
        assert_clean(
            &format!("{args:?} stderr"),
            &String::from_utf8_lossy(&out.stderr),
        );
    }
}

/// Shown normally, hidden in privacy mode.
const NAMES_AND_FOLDERS: &[&str] = &["fix-login", "Refactor parser", "/tmp/work"];

#[test]
fn no_marker_or_hidden_name_in_open_messages() {
    // The fixture folders do not exist, so every open fails with a message,
    // the path most likely to echo a folder.
    let f = fixture();
    let cases: &[&[&str]] = &[
        &["open", SUBAGENTS],
        &["open", RUNNING],
        &["open", RUNNING, "--fork"],
        &["open", DUPES, "--fork"],
        &["open", "not-a-uuid"],
    ];
    for case in cases {
        for private in [false, true] {
            let mut args = case.to_vec();
            args.extend(["--open-in", "here"]);
            if private {
                args.push("--private");
            }
            let out = f.run_any(&args);
            let text = String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr);
            assert!(
                !out.status.success(),
                "{args:?} should not open anything: {text}"
            );
            assert_clean(&format!("{args:?}"), &text);
            if private {
                for hidden in NAMES_AND_FOLDERS {
                    assert!(!text.contains(hidden), "{args:?} shows {hidden:?}: {text}");
                }
            }
        }
    }
}

#[test]
fn privacy_mode_hides_names_and_folders() {
    let f = fixture();
    for args in [["--json", "--private"], ["list", "--private"]] {
        let out = f.stdout(&args);
        for shown_normally in NAMES_AND_FOLDERS {
            assert!(
                !out.contains(shown_normally),
                "{args:?} shows {shown_normally:?}:\n{out}"
            );
        }
        assert!(
            out.contains("aaaaaaaa"),
            "sessions are still told apart by id"
        );
    }
}

#[test]
fn normal_mode_shows_names_and_folders() {
    let f = fixture();
    let out = f.stdout(&["list"]);
    assert!(out.contains("fix-login"));
    assert!(out.contains("/tmp/work/fix-login"));
}

#[test]
fn no_marker_appears_in_a_rendered_frame() {
    use cctop::snapshot::{Options, Poller};
    use cctop::ui::{app::App, render_text};
    use crossterm::event::{KeyCode, KeyEvent};

    let f = fixture();
    let opts = Options {
        config_dir: f.config.clone(),
        window: None,
        since: None,
    };
    let snapshot = Poller::new().poll(&opts);
    for private in [false, true] {
        let mut app = App::new(snapshot.clone());
        app.set_private(private);
        let rows = app.visible().len();
        // Visit every session so each one's detail pane is rendered too.
        for _ in 0..rows {
            for (w, h) in [(120, 30), (80, 24)] {
                let frame = render_text(&mut app, w, h, "08:43:46");
                assert_clean(&format!("frame {w}x{h} private={private}"), &frame);
                if private {
                    assert!(
                        !frame.contains("fix-login") && !frame.contains("/tmp/work"),
                        "{frame}"
                    );
                }
            }
            app.on_key(KeyEvent::from(KeyCode::Down));
        }
    }
}
