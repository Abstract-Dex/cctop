//! `cctop doctor`: prints what cctop detected, to help when the screen looks
//! wrong or empty.

use crate::account::SignIn;
use crate::snapshot::Snapshot;

/// Facts gathered by the caller, so this function only formats.
pub struct Report<'a> {
    pub snapshot: &'a Snapshot,
    pub claude_version: Option<String>,
    pub sign_in: SignIn,
    /// How closed sessions were limited, e.g. "in the last 24h".
    pub since_label: String,
}

pub fn render(report: &Report) -> String {
    let s = report.snapshot;
    let mut out = format!("cctop {}\n\n", env!("CARGO_PKG_VERSION"));
    let mut line = |label: &str, value: String| out.push_str(&format!("{label:<17} {value}\n"));

    let folder = crate::config_dir::tilde(s.config_dir.as_ref());
    if s.config_found {
        line("Config folder", format!("{folder} (found)"));
    } else {
        line(
            "Config folder",
            format!("{folder} (not found: Claude Code is not set up for this user)"),
        );
    }
    line(
        "Claude Code",
        match &report.claude_version {
            Some(version) => version.clone(),
            None => "`claude` not found on PATH".to_string(),
        },
    );
    line(
        "Signed in",
        match &report.sign_in {
            SignIn::ClaudeAccount {
                billing_type: Some(b),
            } => format!("with a Claude account ({b})"),
            SignIn::ClaudeAccount { billing_type: None } => "with a Claude account".to_string(),
            SignIn::ApiKey => "API key in environment".to_string(),
            SignIn::NotSignedIn => "not signed in (sessions can still be listed)".to_string(),
        },
    );
    let running = s.running().count();
    let closed = s.sessions.len() - running;
    line(
        "Sessions",
        format!("{running} running, {closed} closed {}", report.since_label),
    );
    line(
        "Unreadable lines",
        match s.unreadable_lines {
            0 => "none".to_string(),
            n => format!("{n} transcript line(s) skipped"),
        },
    );
    line(
        "Context window",
        "200k, or 1M if the model asks for it or a session passes 200k. A session on a 1M \
         window shows a high percentage until then; --window overrides"
            .to_string(),
    );
    line(
        "Cloud sessions",
        "not shown: sessions on claude.ai/code run on Anthropic's machines and are not stored locally"
            .to_string(),
    );
    out
}
