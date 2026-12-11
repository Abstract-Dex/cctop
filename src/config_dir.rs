//! Finds the Claude config folder: `--config-dir`, else `$CLAUDE_CONFIG_DIR`
//! if set and non-empty, else `~/.claude` (docs/data-sources.md).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The config folder cctop should read, given the `--config-dir` flag.
pub fn resolve(flag: Option<&Path>) -> PathBuf {
    choose(flag, std::env::var_os("CLAUDE_CONFIG_DIR"), home_dir())
}

/// The user's home folder from `$HOME`. `None` if unset or empty.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// Shortens a path under the home folder to `~/…` for display.
pub fn tilde(path: &Path) -> String {
    if let Some(home) = home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

fn choose(flag: Option<&Path>, env: Option<OsString>, home: Option<PathBuf>) -> PathBuf {
    if let Some(flag) = flag {
        return flag.to_path_buf();
    }
    if let Some(env) = env.filter(|e| !e.is_empty()) {
        return PathBuf::from(env);
    }
    home.unwrap_or_default().join(".claude")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_then_env_then_home() {
        let home = Some(PathBuf::from("/home/u"));
        let env = Some(OsString::from("/env/claude"));
        assert_eq!(
            choose(Some(Path::new("/flag")), env.clone(), home.clone()),
            PathBuf::from("/flag")
        );
        assert_eq!(
            choose(None, env, home.clone()),
            PathBuf::from("/env/claude")
        );
        assert_eq!(
            choose(None, Some(OsString::new()), home),
            PathBuf::from("/home/u/.claude")
        );
    }
}
