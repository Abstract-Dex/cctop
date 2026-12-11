//! Small text helpers shared by the live screen and `list`: token counts,
//! ages and truncation. Kept in one place so every output agrees.

/// Token count in a short form: `950`, `2.9k`, `90k`, `1.23M`.
pub fn tokens(n: u64) -> String {
    if n >= 1_000_000 {
        let s = format!("{:.2}", n as f64 / 1e6);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        format!("{s}M")
    } else if n >= 10_000 {
        format!("{:.0}k", n as f64 / 1e3)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

/// How long ago, in the largest whole unit: `0s`, `2m`, `5h`, `3d`.
pub fn ago(seconds: u64) -> String {
    match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3_600 => format!("{}m", s / 60),
        s if s < 86_400 => format!("{}h", s / 3_600),
        s => format!("{}d", s / 86_400),
    }
}

/// Cuts `text` to at most `width` characters, ending with `…` if cut.
pub fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    if width == 0 {
        return String::new();
    }
    let mut cut: String = text.chars().take(width - 1).collect();
    cut.push('…');
    cut
}

/// Local wall-clock time as `HH:MM:SS`, for the header.
pub fn clock(epoch_secs: u64) -> String {
    let time = epoch_secs as libc::time_t;
    // SAFETY: localtime_r writes only into the `tm` we pass; a zeroed `tm` is
    // a valid value of this plain C struct.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return "--:--:--".to_string();
        }
        tm
    };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Colour band for a context fraction: below 60% ok, to 85% warn, above hot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Hot,
}

pub fn level(fraction: f64) -> Level {
    if fraction >= 0.85 {
        Level::Hot
    } else if fraction >= 0.60 {
        Level::Warn
    } else {
        Level::Ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts() {
        assert_eq!(tokens(950), "950");
        assert_eq!(tokens(2_900), "2.9k");
        assert_eq!(tokens(90_123), "90k");
        assert_eq!(tokens(1_230_000), "1.23M");
        assert_eq!(tokens(1_000_000), "1M");
    }

    #[test]
    fn ages_and_truncation() {
        assert_eq!(ago(0), "0s");
        assert_eq!(ago(150), "2m");
        assert_eq!(ago(2 * 86_400 + 5), "2d");
        assert_eq!(truncate("fix-login", 20), "fix-login");
        assert_eq!(truncate("fix-login-redirect", 8), "fix-log…");
    }

    #[test]
    fn levels() {
        assert_eq!(level(0.59), Level::Ok);
        assert_eq!(level(0.60), Level::Warn);
        assert_eq!(level(0.88), Level::Hot);
    }
}
