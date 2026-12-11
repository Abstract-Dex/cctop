//! Decides each session's context window (ADR-0004).
//!
//! Transcripts name the model but not its window, and one model can run with
//! a 200k or a 1M window, so this is a best guess from what is on disk.

/// The usual window, and the one rule 4 falls back to.
pub const DEFAULT_WINDOW: u64 = 200_000;
/// The large window some models can run with.
pub const LARGE_WINDOW: u64 = 1_000_000;

/// Returns the context window in tokens. The first rule that applies wins.
pub fn context_window(
    flag: Option<u64>,
    requested_model: Option<&str>,
    model: Option<&str>,
    peak_context: u64,
) -> u64 {
    // 1. The user told us with `--window`.
    if let Some(window) = flag {
        return window;
    }
    // 2. Claude Code marks 1M-window requests with a `[1m]` suffix, usually on
    //    `requestedModel` only.
    let has_1m = |name: Option<&str>| name.is_some_and(|n| n.contains("[1m]"));
    if has_1m(requested_model) || has_1m(model) {
        return LARGE_WINDOW;
    }
    // 3. A 200k window cannot hold more than 200k, so it must be the large one.
    if peak_context > DEFAULT_WINDOW {
        return LARGE_WINDOW;
    }
    // 4. Otherwise assume the usual window.
    DEFAULT_WINDOW
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_adr_0004_rules_in_order() {
        // Rule 1: the flag wins over everything.
        assert_eq!(
            context_window(Some(500_000), Some("claude-opus-5-5[1m]"), None, 900_000),
            500_000
        );
        // Rule 2: a [1m] suffix on either model field.
        assert_eq!(
            context_window(
                None,
                Some("claude-opus-5-5[1m]"),
                Some("claude-opus-5-5"),
                10
            ),
            1_000_000
        );
        assert_eq!(
            context_window(None, None, Some("claude-sonnet-5-5[1m]"), 10),
            1_000_000
        );
        // Rule 3: context has ever passed 200k.
        assert_eq!(
            context_window(None, None, Some("claude-opus-5-5"), 200_001),
            1_000_000
        );
        assert_eq!(
            context_window(None, None, Some("claude-opus-5-5"), 200_000),
            200_000
        );
        // Rule 4: default.
        assert_eq!(context_window(None, None, None, 0), 200_000);
    }
}
