//! Reads registry entries (`sessions/<pid>.json`) and keeps those whose pid is
//! alive. Claude Code writes one per running process and may leave stale ones
//! behind after a crash, so the pid check is what makes a session "running".

use serde::Deserialize;
use std::path::Path;

/// One running Claude Code process, as its registry entry describes it.
#[derive(Debug, Clone, Deserialize)]
pub struct RegistryEntry {
    pub pid: i32,
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub cwd: Option<String>,
    pub name: Option<String>,
    pub status: Option<String>,
    pub version: Option<String>,
    pub entrypoint: Option<String>,
    /// Milliseconds since the epoch.
    #[serde(rename = "startedAt")]
    pub started_at: Option<u64>,
}

/// Registry entries whose process is alive. Unreadable files are skipped.
pub fn read_running(config_dir: &Path) -> Vec<RegistryEntry> {
    let Ok(dir) = std::fs::read_dir(config_dir.join("sessions")) else {
        return Vec::new();
    };
    let mut entries: Vec<RegistryEntry> = Vec::new();
    for item in dir.flatten() {
        let path = item.path();
        // Only `<pid>.json`. The folder also holds `<pid>.<hash>.key` files,
        // which must never be opened (ADR-0002).
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(entry) = serde_json::from_slice::<RegistryEntry>(&bytes) else {
            continue;
        };
        if !pid_alive(entry.pid) {
            continue;
        }
        // Two live entries for one session should not happen; keep the newer.
        match entries
            .iter_mut()
            .find(|e| e.session_id == entry.session_id)
        {
            Some(existing) if existing.started_at < entry.started_at => *existing = entry,
            Some(_) => {}
            None => entries.push(entry),
        }
    }
    entries
}

/// Whether a process with this pid exists. Unix only; Windows support later
/// means replacing this one function.
///
/// `kill(pid, 0)` sends no signal, only checks: success or `EPERM` (exists but
/// owned by someone else) means alive, `ESRCH` means gone. A reused pid can
/// make a dead session look alive; that is rare and accepted.
pub fn pid_alive(pid: i32) -> bool {
    // 0 and negative pids address process groups, never one process.
    if pid <= 0 {
        return false;
    }
    // SAFETY: kill with signal 0 performs only the existence and permission check.
    let result = unsafe { libc::kill(pid, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_pid_is_alive_and_group_pids_are_not() {
        assert!(pid_alive(std::process::id() as i32));
        assert!(!pid_alive(0));
        assert!(!pid_alive(-1));
        assert!(!pid_alive(i32::MAX - 1));
    }
}
