//! Opens a session with `claude --resume` (ADR-0006): builds the argument
//! list, picks a launcher, and starts it.
//!
//! Commands are built as argument lists, never shell strings, except for the
//! two AppleScript launchers, where `shell_quote` and `applescript_string`
//! are the only way data gets into the script.

use crate::snapshot::Session;
use std::path::Path;
use std::process::{Command, Stdio};

mod plan;
mod quote;
pub use plan::{Mode, Plan, Target, plan};
pub use quote::{applescript_string, is_uuid, shell_quote};

/// `--open-in`: where opened sessions run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OpenIn {
    /// The terminal cctop runs in: tmux, iTerm2, Ghostty, Rex or Terminal;
    /// in place for any other.
    Auto,
    Here,
    Tmux,
    Terminal,
    Iterm,
    Ghostty,
    Rex,
    Desktop,
}

/// A launcher: where one opened session runs (see GLOSSARY.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launcher {
    Here,
    Tmux,
    Terminal,
    Iterm,
    Ghostty,
    Rex,
    Desktop,
}

impl Launcher {
    /// Completes "Opened my-api …" in the status line.
    pub fn place(self) -> &'static str {
        match self {
            Launcher::Here => "here",
            Launcher::Tmux => "in a new tmux window",
            Launcher::Terminal => "in a new Terminal window",
            Launcher::Iterm => "in a new iTerm2 window",
            Launcher::Ghostty => "in a new Ghostty window",
            Launcher::Rex => "in a new Rex tab",
            Launcher::Desktop => "in the Claude desktop app",
        }
    }
}

/// The parts of the environment `auto` looks at.
pub struct Environment {
    pub in_tmux: bool,
    /// `__CFBundleIdentifier`: macOS sets it to the app that started the
    /// shell (the terminal), and every program in that terminal inherits it.
    pub bundle_id: Option<String>,
    /// `TERM_PROGRAM`, which most terminals set to their own name.
    pub term_program: Option<String>,
    pub macos: bool,
}

impl Environment {
    pub fn current() -> Self {
        Environment {
            in_tmux: std::env::var_os("TMUX").is_some_and(|v| !v.is_empty()),
            bundle_id: std::env::var("__CFBundleIdentifier").ok(),
            term_program: std::env::var("TERM_PROGRAM").ok(),
            macos: cfg!(target_os = "macos"),
        }
    }

    /// The macOS terminal app cctop runs in, if it is one cctop can open a
    /// window in. The bundle id is checked first: Rex draws with Ghostty and
    /// may report `TERM_PROGRAM=ghostty`.
    fn host_terminal(&self) -> Option<Launcher> {
        if !self.macos {
            return None;
        }
        let by_bundle = match self.bundle_id.as_deref() {
            Some("com.googlecode.iterm2") => Some(Launcher::Iterm),
            Some("com.mitchellh.ghostty") => Some(Launcher::Ghostty),
            Some("com.superlogical.rex") => Some(Launcher::Rex),
            Some("com.apple.Terminal") => Some(Launcher::Terminal),
            _ => None,
        };
        by_bundle.or(match self.term_program.as_deref() {
            Some("iTerm.app") => Some(Launcher::Iterm),
            Some("ghostty") => Some(Launcher::Ghostty),
            Some("Apple_Terminal") => Some(Launcher::Terminal),
            _ => None,
        })
    }
}

/// Resolves `--open-in` to a launcher. `auto` opens in the terminal cctop
/// runs in (ADR-0007): a new tmux window, else a new window or tab of the
/// same terminal app, else in place.
pub fn pick(open_in: OpenIn, env: &Environment) -> Launcher {
    match open_in {
        OpenIn::Here => Launcher::Here,
        OpenIn::Tmux => Launcher::Tmux,
        OpenIn::Terminal => Launcher::Terminal,
        OpenIn::Iterm => Launcher::Iterm,
        OpenIn::Ghostty => Launcher::Ghostty,
        OpenIn::Rex => Launcher::Rex,
        OpenIn::Desktop => Launcher::Desktop,
        OpenIn::Auto if env.in_tmux => Launcher::Tmux,
        OpenIn::Auto => env.host_terminal().unwrap_or(Launcher::Here),
    }
}

/// Checks a session can be opened as asked, picks the launcher and plans the
/// command. Shared by Enter on the screen and `cctop open`. `name` is the
/// name as displayed (redacted in privacy mode).
pub fn prepare(
    session: &Session,
    name: &str,
    fork: bool,
    private: bool,
    open_in: OpenIn,
) -> Result<(Launcher, Plan), String> {
    if session.running && !fork {
        // Two processes writing one transcript would corrupt it (ADR-0006).
        let pid = session
            .pid
            .map(|p| format!(" (pid {p})"))
            .unwrap_or_default();
        return Err(format!(
            "{name} is running{pid}; open a fork instead (f, or --fork)"
        ));
    }
    if !session.running && fork {
        return Err(format!("{name} is not running; open it without forking"));
    }
    let Some(folder) = session.folder.as_deref() else {
        return Err(format!("The folder of {name} is unknown"));
    };
    let launcher = pick(open_in, &Environment::current());
    let target = Target {
        id: &session.id,
        folder: Path::new(folder),
        name,
        fork,
        private,
    };
    Ok((launcher, plan(launcher, &target)?))
}

/// The status line after a successful open.
pub fn opened(launcher: Launcher, name: &str, fork: bool) -> String {
    let what = if fork {
        format!("a fork of {name}")
    } else {
        name.to_string()
    };
    match launcher {
        Launcher::Here => format!("Back from {what}"),
        _ => format!("Opened {what} {}", launcher.place()),
    }
}

/// Starts a planned command. For `Foreground` the caller must hand over the
/// terminal first; this waits until `claude` exits.
pub fn start(plan: &Plan) -> Result<(), String> {
    if !on_path("claude") {
        return Err("`claude` not found on PATH".to_string());
    }
    let mut command = Command::new(&plan.program);
    command.args(&plan.args).current_dir(&plan.cwd);
    let not_found = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => format!("`{}` not found on PATH", plan.program),
        _ => format!("Could not start {}: {e}", plan.program),
    };
    match plan.mode {
        Mode::Foreground => {
            let _guard = IgnoreInterrupt::new();
            command.status().map_err(not_found)?;
        }
        Mode::Detached => {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(not_found)?;
        }
        Mode::UntilOpened => {
            let output = command.stdin(Stdio::null()).output().map_err(not_found)?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let first = stderr.lines().next().unwrap_or("").trim();
                let first = crate::format::truncate(first, 80);
                return Err(format!("{} failed: {first}", plan.program));
            }
        }
    }
    Ok(())
}

/// While `claude` runs in the foreground, Ctrl-C reaches the whole process
/// group, cctop included. A do-nothing handler keeps cctop alive. Unlike
/// `SIG_IGN`, a handler is reset to the default on exec, so `claude` still
/// gets Ctrl-C as usual. Dropping the guard puts the old handler back.
struct IgnoreInterrupt(libc::sighandler_t);

extern "C" fn do_nothing(_: libc::c_int) {}

impl IgnoreInterrupt {
    fn new() -> Self {
        let handler = do_nothing as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SAFETY: installs a handler that does nothing, which is async-signal-safe.
        IgnoreInterrupt(unsafe { libc::signal(libc::SIGINT, handler) })
    }
}

impl Drop for IgnoreInterrupt {
    fn drop(&mut self) {
        // SAFETY: restores the handler `signal` returned in `new`.
        unsafe { libc::signal(libc::SIGINT, self.0) };
    }
}

/// Whether `program` is an executable file in a `PATH` folder. Looks at
/// file metadata only; nothing is run.
fn on_path(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|dir| {
        std::fs::metadata(dir.join(program))
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(tmux: bool, bundle: Option<&str>, term: Option<&str>, macos: bool) -> Environment {
        Environment {
            in_tmux: tmux,
            bundle_id: bundle.map(String::from),
            term_program: term.map(String::from),
            macos,
        }
    }

    #[test]
    fn auto_opens_in_the_terminal_cctop_runs_in() {
        let auto = |e: Environment| pick(OpenIn::Auto, &e);
        // tmux first: a new window in the same tmux.
        assert_eq!(
            auto(env(true, Some("com.mitchellh.ghostty"), None, true)),
            Launcher::Tmux
        );
        // The app that started the shell, by bundle id.
        assert_eq!(
            auto(env(false, Some("com.mitchellh.ghostty"), None, true)),
            Launcher::Ghostty
        );
        assert_eq!(
            auto(env(false, Some("com.superlogical.rex"), None, true)),
            Launcher::Rex
        );
        assert_eq!(
            auto(env(false, Some("com.googlecode.iterm2"), None, true)),
            Launcher::Iterm
        );
        assert_eq!(
            auto(env(false, Some("com.apple.Terminal"), None, true)),
            Launcher::Terminal
        );
        // The bundle id wins: Rex draws with Ghostty and may say so in TERM_PROGRAM.
        assert_eq!(
            auto(env(
                false,
                Some("com.superlogical.rex"),
                Some("ghostty"),
                true
            )),
            Launcher::Rex
        );
        // Without a bundle id, TERM_PROGRAM.
        assert_eq!(
            auto(env(false, None, Some("ghostty"), true)),
            Launcher::Ghostty
        );
        assert_eq!(
            auto(env(false, None, Some("iTerm.app"), true)),
            Launcher::Iterm
        );
        assert_eq!(
            auto(env(false, None, Some("Apple_Terminal"), true)),
            Launcher::Terminal
        );
        // Any other terminal (an editor's, SSH, Linux): open in place, never
        // in some other app.
        assert_eq!(
            auto(env(false, Some("dev.zed.Zed"), Some("zed"), true)),
            Launcher::Here
        );
        assert_eq!(auto(env(false, None, None, true)), Launcher::Here);
        assert_eq!(
            auto(env(false, Some("com.mitchellh.ghostty"), None, false)),
            Launcher::Here
        );
        // An explicit --open-in wins over everything.
        assert_eq!(
            pick(OpenIn::Desktop, &env(true, None, None, false)),
            Launcher::Desktop
        );
        assert_eq!(
            pick(OpenIn::Rex, &env(false, None, None, true)),
            Launcher::Rex
        );
    }
}
