//! `cctop --json` against the fixture config folder. Expected numbers are
//! worked out by hand from the fixture transcripts.

mod common;
use common::*;
use serde_json::Value;

fn sessions(json: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(json).unwrap();
    v["sessions"].as_array().unwrap().clone()
}

fn find<'a>(sessions: &'a [Value], id: &str) -> &'a Value {
    sessions
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("{id} missing"))
}

#[test]
fn lists_running_and_recent_sessions_running_first() {
    let f = fixture();
    let s = sessions(&f.stdout(&["--json"]));
    let ids: Vec<&str> = s.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 6, "{ids:?}");
    assert_eq!(ids[0], RUNNING);
    assert!(
        !ids.contains(&EMPTY),
        "a session with no API call is left out"
    );
    assert!(!ids.contains(&OLD), "older than --since 24h");

    let all = sessions(&f.stdout(&["--json", "--since", "all"]));
    assert_eq!(all.len(), 7);
}

#[test]
fn running_session_numbers() {
    let f = fixture();
    let s = sessions(&f.stdout(&["--json"]));
    let a = find(&s, RUNNING);
    assert_eq!(a["name"], "fix-login");
    assert_eq!(a["status"], "busy");
    assert_eq!(a["running"], true);
    assert_eq!(a["pid"], std::process::id());
    assert_eq!(a["folder"], "/tmp/work/fix-login");
    assert_eq!(a["context"], 23005);
    assert_eq!(a["context_window"], 200_000);
    assert_eq!(a["api_calls"], 2);
    assert_eq!(a["history"], serde_json::json!([21010, 23005]));
    assert_eq!(
        a["totals"],
        serde_json::json!({"input": 15, "cache_write": 3000, "cache_read": 41000, "output": 400})
    );
    assert_eq!(
        a["last_turn"],
        serde_json::json!({"input": 5, "cache_write": 2000, "cache_read": 21000, "output": 300})
    );
}

#[test]
fn closed_session_with_sidechain_and_subagents() {
    let f = fixture();
    let s = sessions(&f.stdout(&["--json"]));
    let b = find(&s, SUBAGENTS);
    assert_eq!(b["status"], "closed", "its registry pid is dead");
    assert_eq!(
        b["name"], "Refactor parser",
        "AI title, not the stale registry name"
    );
    assert_eq!(b["folder"], "/tmp/work/parser");
    assert_eq!(
        b["context"], 10001,
        "the sidechain record does not set context"
    );
    assert_eq!(b["totals"]["output"], 70);
    assert_eq!(b["totals"]["input"], 8);
    assert_eq!(b["subagents"], 2, "calls.jsonl.record is ignored");
    assert_eq!(
        b["subagent_totals"],
        serde_json::json!({"input": 3, "cache_write": 100, "cache_read": 900, "output": 100})
    );
}

#[test]
fn compaction_duplicates_partial_line_and_1m_window() {
    let f = fixture();
    let s = sessions(&f.stdout(&["--json"]));

    let c = find(&s, COMPACTED);
    assert_eq!(c["compacted"], true);
    assert_eq!(c["compactions"], 1);

    let d = find(&s, DUPES);
    assert_eq!(d["api_calls"], 3);
    assert_eq!(
        d["totals"],
        serde_json::json!({"input": 111, "cache_write": 22, "cache_read": 33, "output": 49})
    );
    assert_eq!(d["context"], 100);

    let e = find(&s, PARTIAL);
    assert_eq!(
        e["api_calls"], 1,
        "the half-written line is not counted yet"
    );
    assert_eq!(e["context"], 1000);

    let big = find(&s, BIG);
    assert_eq!(big["context"], 300_000);
    assert_eq!(big["context_window"], 1_000_000);

    let v: Value = serde_json::from_str(&f.stdout(&["--json"])).unwrap();
    assert_eq!(v["unreadable_lines"], 1);
}

#[test]
fn window_flag_overrides_detection() {
    let f = fixture();
    let s = sessions(&f.stdout(&["--json", "--window", "500000"]));
    assert_eq!(find(&s, BIG)["context_window"], 500_000);
    assert_eq!(find(&s, RUNNING)["context_window"], 500_000);
}
