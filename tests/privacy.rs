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

#[test]
fn privacy_mode_hides_names_and_folders() {
    let f = fixture();
    for args in [["--json", "--private"], ["list", "--private"]] {
        let out = f.stdout(&args);
        for shown_normally in ["fix-login", "Refactor parser", "/tmp/work"] {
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
