//! Getting data safely into commands (ADR-0006): the session id check, the
//! one shell quoting function, the AppleScript string escape, and the tmux
//! window name. Each is tested with hostile input.

/// Whether `id` has the 8-4-4-4-12 hex shape of a session id. Checked before
/// an id goes into any command.
pub fn is_uuid(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, len)| g.len() == len && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Quotes one argument for a POSIX shell: wrap in single quotes, and turn
/// each `'` into `'\''` (close quote, escaped quote, reopen). Inside single
/// quotes nothing else is special, so `$`, backticks, `\`, `"` and line
/// breaks are all literal. The only quoting function cctop uses.
pub fn shell_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', r"'\''"))
}

/// An AppleScript string literal: `\` and `"` escaped, wrapped in quotes.
pub fn applescript_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', r"\\").replace('"', "\\\""))
}

/// A tmux window name from a session name. tmux expands `#{…}` formats in
/// some places, so keep only plain characters, and keep it short.
pub fn window_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " ._-".contains(c) {
                c
            } else {
                '-'
            }
        })
        .take(30)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tmux_window_name_cannot_carry_format_sequences() {
        assert_eq!(window_name("fix #{pane_pid} $(x)"), "fix --pane_pid- --x-");
        assert_eq!(window_name(&"a".repeat(50)).len(), 30);
    }

    #[test]
    fn shell_quote_survives_hostile_folder_names() {
        assert_eq!(shell_quote("plain"), "'plain'");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(shell_quote(r#"a"b\c"#), r#"'a"b\c'"#);
        assert_eq!(shell_quote("$(rm -rf ~)"), "'$(rm -rf ~)'");
        assert_eq!(shell_quote("`id`"), "'`id`'");
        assert_eq!(shell_quote("a\nb"), "'a\nb'");
    }

    #[test]
    fn shell_quote_round_trips_through_sh() {
        for hostile in [
            "a b",
            "it's",
            r#"a"b\c"#,
            "$(echo pwned)",
            "`echo pwned`",
            "a\nb",
            "'; echo pwned; '",
        ] {
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("printf %s {}", shell_quote(hostile)))
                .output()
                .unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), hostile);
        }
    }

    #[test]
    fn applescript_string_escapes_backslash_and_quote() {
        assert_eq!(applescript_string("plain"), "\"plain\"");
        assert_eq!(applescript_string(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(applescript_string(r"a\b"), r#""a\\b""#);
        assert_eq!(applescript_string(r#"'\''"#), r#""'\\''""#);
        // Not special inside an AppleScript string: passed through unchanged.
        assert_eq!(applescript_string("a b $(x) `y`"), "\"a b $(x) `y`\"");
    }
}
