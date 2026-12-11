//! Signed-in check and Claude Code version, without touching secrets.
//!
//! `~/.claude.json` holds the user's email, name, organization and IDs. We
//! deserialize it into a struct naming only `oauthAccount.billingType`, so
//! serde skips everything else and it is never held in memory (ADR-0002).
//! `ANTHROPIC_API_KEY` is checked for presence only.

use serde::Deserialize;
use std::path::Path;
use std::process::{Command, Stdio};

/// How the user is signed in, as far as local files tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    /// `oauthAccount` is present. `billing_type` only if it looks like a
    /// short lowercase identifier.
    ClaudeAccount {
        billing_type: Option<String>,
    },
    ApiKey,
    NotSignedIn,
}

#[derive(Deserialize)]
struct ClaudeJson {
    #[serde(rename = "oauthAccount")]
    oauth_account: Option<OauthAccount>,
}

#[derive(Deserialize)]
struct OauthAccount {
    #[serde(rename = "billingType")]
    billing_type: Option<String>,
}

/// Checks `~/.claude.json`, plus `<config folder>/.claude.json` when the
/// config folder is not the default `~/.claude` (Claude Code is believed to
/// keep it there when `CLAUDE_CONFIG_DIR` is set), then the API key. Only
/// those two paths are on the allowlist (docs/data-sources.md).
pub fn detect(config_dir: &Path, home: Option<&Path>) -> SignIn {
    let default_dir = home.map(|h| h.join(".claude"));
    let custom = default_dir.as_deref() != Some(config_dir);
    let candidates = [
        custom.then(|| config_dir.join(".claude.json")),
        home.map(|h| h.join(".claude.json")),
    ];
    for path in candidates.into_iter().flatten() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if let Ok(ClaudeJson {
            oauth_account: Some(account),
        }) = serde_json::from_slice(&bytes)
        {
            let billing_type = account.billing_type.filter(|b| is_identifier(b));
            return SignIn::ClaudeAccount { billing_type };
        }
    }
    if api_key_set() {
        return SignIn::ApiKey;
    }
    SignIn::NotSignedIn
}

/// Whether `ANTHROPIC_API_KEY` is set. Uses `getenv` and checks only that the
/// pointer is non-null, so the key's value is never read or copied.
fn api_key_set() -> bool {
    // SAFETY: getenv with a valid C string; cctop never calls setenv, so the
    // environment is not mutated concurrently.
    unsafe { !libc::getenv(c"ANTHROPIC_API_KEY".as_ptr()).is_null() }
}

/// A short lowercase identifier like `stripe_subscription`. Anything else is
/// not shown, in case the field ever holds something personal.
fn is_identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 32
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_' || c == '-')
}

/// The version printed by `claude --version`, if `claude` is on PATH. Only
/// the leading version number is kept.
pub fn claude_version() -> Option<String> {
    let output = Command::new("claude")
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text.split_whitespace().next()?;
    let looks_like_version = !version.is_empty()
        && version.len() <= 32
        && version.chars().all(|c| c.is_ascii_digit() || c == '.');
    looks_like_version.then(|| version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_billing_type() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"a@b.c","billingType":"stripe_subscription"}}"#,
        )
        .unwrap();
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(
            detect(empty.path(), Some(dir.path())),
            SignIn::ClaudeAccount {
                billing_type: Some("stripe_subscription".into())
            }
        );
    }

    #[test]
    fn reads_the_config_folder_copy_only_for_a_custom_config_folder() {
        let home = tempfile::tempdir().unwrap();
        let default = home.path().join(".claude");
        std::fs::create_dir(&default).unwrap();
        std::fs::write(default.join(".claude.json"), r#"{"oauthAccount":{}}"#).unwrap();
        // Not on the allowlist for the default folder, so not read.
        assert_ne!(
            detect(&default, Some(home.path())),
            SignIn::ClaudeAccount { billing_type: None }
        );
        let custom = tempfile::tempdir().unwrap();
        std::fs::write(custom.path().join(".claude.json"), r#"{"oauthAccount":{}}"#).unwrap();
        assert_eq!(
            detect(custom.path(), Some(home.path())),
            SignIn::ClaudeAccount { billing_type: None }
        );
    }

    #[test]
    fn hides_a_billing_type_that_is_not_an_identifier() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".claude.json"),
            r#"{"oauthAccount":{"billingType":"Someone@Example.com"}}"#,
        )
        .unwrap();
        assert_eq!(
            detect(dir.path(), None),
            SignIn::ClaudeAccount { billing_type: None }
        );
    }
}
