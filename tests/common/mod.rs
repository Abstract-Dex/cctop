//! Shared test setup: copies `tests/fixtures` into a temp folder and makes it
//! look live. The running session's registry entry gets this test process's
//! own pid (so it reads as alive), and the "old" transcript gets an mtime
//! three days back (so `--since 24h` leaves it out).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, SystemTime};

pub const RUNNING: &str = "aaaaaaaa-1111-4111-8111-111111111111";
pub const SUBAGENTS: &str = "bbbbbbbb-2222-4222-8222-222222222222";
pub const COMPACTED: &str = "cccccccc-3333-4333-8333-333333333333";
pub const DUPES: &str = "dddddddd-4444-4444-8444-444444444444";
pub const PARTIAL: &str = "eeeeeeee-5555-4555-8555-555555555555";
pub const BIG: &str = "ffffffff-6666-4666-8666-666666666666";
pub const EMPTY: &str = "12345678-7777-4777-8777-777777777777";
pub const OLD: &str = "99999999-8888-4888-8888-888888888888";

/// The planted secrets. None may appear in any output.
pub const MARKERS: &[&str] = &["SECRET", "sk-ant-", "example.com"];

pub struct Fixture {
    _dir: tempfile::TempDir,
    pub home: PathBuf,
    pub config: PathBuf,
}

pub fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    copy_dir(&src.join("config"), &dir.path().join("config"));
    copy_dir(&src.join("home"), &dir.path().join("home"));
    let config = dir.path().join("config");

    let pid = std::process::id();
    let entry = std::fs::read_to_string(src.join("running-entry.json"))
        .unwrap()
        .replace("__PID__", &pid.to_string());
    std::fs::write(config.join(format!("sessions/{pid}.json")), entry).unwrap();

    let old = config.join(format!("projects/-tmp-work-old/{OLD}.jsonl"));
    let three_days_ago = SystemTime::now() - Duration::from_secs(3 * 86_400);
    std::fs::File::options()
        .write(true)
        .open(old)
        .unwrap()
        .set_modified(three_days_ago)
        .unwrap();

    Fixture {
        home: dir.path().join("home"),
        config,
        _dir: dir,
    }
}

impl Fixture {
    /// Runs the cctop binary against this fixture with a clean environment:
    /// no API key, no `claude` on PATH, HOME pointing at the fixture home.
    pub fn run(&self, args: &[&str]) -> Output {
        let output = self.run_any(args);
        assert!(
            output.status.success(),
            "cctop {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    /// Like `run`, but a failing exit is fine. With PATH empty, `cctop open`
    /// can never start `claude`, `tmux` or `osascript`.
    pub fn run_any(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cctop"))
            .arg("--config-dir")
            .arg(&self.config)
            .args(args)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", "")
            .output()
            .unwrap()
    }

    pub fn stdout(&self, args: &[&str]) -> String {
        String::from_utf8(self.run(args).stdout).unwrap()
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for item in std::fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        let target = to.join(item.file_name());
        if item.file_type().unwrap().is_dir() {
            copy_dir(&item.path(), &target);
        } else {
            std::fs::copy(item.path(), target).unwrap();
        }
    }
}
