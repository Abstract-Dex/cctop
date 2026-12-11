//! The one-shot outputs: `cctop list` (a plain table) and `cctop --json`.

use crate::format::{self, Level};
use crate::snapshot::Snapshot;

/// The snapshot as pretty JSON.
pub fn json(snapshot: &Snapshot) -> String {
    serde_json::to_string_pretty(snapshot).expect("snapshot serializes")
}

/// The session table. `color` adds ANSI colours; pass false when stdout is
/// not a terminal so pipes get plain text. `since_label` ("in the last 24h")
/// completes the message shown when there are no sessions.
pub fn list(snapshot: &Snapshot, color: bool, since_label: &str) -> String {
    if !snapshot.config_found {
        return format!(
            "Claude Code not found: no folder at {}\n",
            snapshot.config_dir
        );
    }
    if snapshot.sessions.is_empty() {
        return format!("No sessions {since_label}\n");
    }
    let paint = |text: String, code: &str| {
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text
        }
    };
    let mut out = format!(
        "{:<24}  {:<8}  {:>16}  {:>4}  {:>6}  {:>4}  {}\n",
        "SESSION", "STATUS", "CONTEXT", "%", "OUTPUT", "LAST", "FOLDER"
    );
    for s in &snapshot.sessions {
        let status = format!("{:<8}", format::truncate(&s.status, 8));
        let status = match s.status.as_str() {
            "busy" => paint(status, "34"),
            "closed" => paint(status, "90"),
            _ => paint(status, "32"),
        };
        let (context, percent) = if s.compacted {
            ("compacted".to_string(), "—".to_string())
        } else {
            let fraction = s.context_fraction();
            let percent = format!("{:>3.0}%", fraction * 100.0);
            let code = match format::level(fraction) {
                Level::Ok => "32",
                Level::Warn => "33",
                Level::Hot => "31",
            };
            let context = format!(
                "{}/{}",
                format::tokens(s.context),
                format::tokens(s.context_window)
            );
            (context, paint(percent, code))
        };
        let age = snapshot.generated_at.saturating_sub(s.last_active);
        out.push_str(&format!(
            "{:<24}  {}  {:>16}  {:>4}  {:>6}  {:>4}  {}\n",
            format::truncate(&s.name, 24),
            status,
            context,
            percent,
            format::tokens(s.all_output()),
            format::ago(age),
            s.folder
                .as_deref()
                .map(|f| crate::config_dir::tilde(f.as_ref()))
                .unwrap_or_default(),
        ));
    }
    out
}
