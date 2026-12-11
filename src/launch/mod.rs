//! Opens a session with `claude --resume` (ADR-0006): builds the argument
//! list, picks a launcher, and starts it.
//!
//! Commands are built as argument lists, never shell strings, except for the
//! two AppleScript launchers, where `shell_quote` and `applescript_string`
//! are the only way data gets into the script.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod quote;
use quote::window_name;
pub use quote::{applescript_string, is_uuid, shell_quote};

/// `--open-in`: where opened sessions run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OpenIn {
    /// tmux if inside tmux, else iTerm2 or Terminal on macOS, else here.
    Auto,
    Here,
    Tmux,
    Terminal,
    Iterm,
    Desktop,
}

/// A launcher: where one opened session runs (see GLOSSARY.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launcher {
    Here,
    Tmux,
    Terminal,
    Iterm,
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
            Launcher::Desktop => "in the Claude desktop app",
        }
    }
}

/// The parts of the environment `auto` looks at.
pub struct Environment {
    pub in_tmux: bool,
    pub term_program: Option<String>,
    pub macos: bool,
}

impl Environment {
    pub fn current() -> Self {
        Environment {
            in_tmux: std::env::var_os("TMUX").is_some_and(|v| !v.is_empty()),
            term_program: std::env::var("TERM_PROGRAM").ok(),
            macos: cfg!(target_os = "macos"),
        }
    }
}

/// Resolves `--open-in` to a launcher; `auto` follows ADR-0006's order.
pub fn pick(open_in: OpenIn, env: &Environment) -> Launcher {
    match open_in {
        OpenIn::Here => Launcher::Here,
        OpenIn::Tmux => Launcher::Tmux,
        OpenIn::Terminal => Launcher::Terminal,
        OpenIn::Iterm => Launcher::Iterm,
        OpenIn::Desktop => Launcher::Desktop,
        OpenIn::Auto if env.in_tmux => Launcher::Tmux,
        OpenIn::Auto if env.macos && env.term_program.as_deref() == Some("iTerm.app") => {
            Launcher::Iterm
        }
        OpenIn::Auto if env.macos => Launcher::Terminal,
        OpenIn::Auto => Launcher::Here,
    }
}

/// The session to open.
pub struct Target<'a> {
    pub id: &'a str,
    /// The session's working folder; `claude --resume` looks sessions up by it.
    pub folder: &'a Path,
    /// Shown as the tmux window name. Pass the redacted name in privacy mode.
    pub name: &'a str,
    /// Open a fork (`--fork-session`) instead of resuming. Required for a
    /// running session: two processes writing one transcript would corrupt it.
    pub fork: bool,
}

/// A command ready to start.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// cctop hands the terminal to this command and waits (the `here` launcher).
    pub foreground: bool,
    /// Started and left running; cctop does not wait (the `desktop` launcher).
    pub detached: bool,
}

/// Builds the command a launcher would run, after checking the id is a UUID
/// and the folder exists. Errors are short messages for the status line.
pub fn plan(launcher: Launcher, target: &Target) -> Result<Plan, String> {
    if !is_uuid(target.id) {
        return Err(format!("Not a session id: {}", target.id));
    }
    if !target.folder.is_dir() {
        return Err(format!(
            "Folder no longer exists: {}",
            target.folder.display()
        ));
    }
    let folder = target
        .folder
        .to_str()
        .ok_or("Folder name is not valid UTF-8")?;
    let mut claude = vec!["--resume".to_string(), target.id.to_string()];
    if target.fork {
        claude.push("--fork-session".to_string());
    }
    let plan = |program: &str, args: Vec<String>, foreground: bool, detached: bool| Plan {
        program: program.to_string(),
        args,
        cwd: target.folder.to_path_buf(),
        foreground,
        detached,
    };
    Ok(match launcher {
        Launcher::Here => plan("claude", claude, true, false),
        Launcher::Tmux => {
            // With more than one argument after `--`, tmux runs the command
            // directly rather than through a shell.
            let mut args: Vec<String> = [
                "new-window",
                "-c",
                folder,
                "-n",
                &window_name(target.name),
                "--",
                "claude",
            ]
            .map(String::from)
            .to_vec();
            args.extend(claude);
            plan("tmux", args, false, false)
        }
        Launcher::Terminal | Launcher::Iterm => {
            // A line break would end the AppleScript string's command early in
            // the new window's shell; refuse rather than reason about it.
            if folder.chars().any(char::is_control) {
                return Err("Folder name has a line break; use --open-in here or tmux".to_string());
            }
            let mut words = vec![shell_quote("claude")];
            words.extend(claude.iter().map(|a| shell_quote(a)));
            let shell = format!("cd {} && {}", shell_quote(folder), words.join(" "));
            let script = if launcher == Launcher::Terminal {
                format!(
                    "tell application \"Terminal\"\n    activate\n    do script {}\nend tell",
                    applescript_string(&shell)
                )
            } else {
                format!(
                    "tell application \"iTerm\"\n    activate\n    set newWindow to (create window with default profile)\n    tell current session of newWindow to write text {}\nend tell",
                    applescript_string(&shell)
                )
            };
            plan("osascript", vec!["-e".to_string(), script], false, false)
        }
        Launcher::Desktop => {
            if target.fork {
                // `--desktop` with `--fork-session` is not an allowlisted command.
                return Err(
                    "Forking into the desktop app is not supported; use another --open-in"
                        .to_string(),
                );
            }
            let mut args = vec!["--desktop".to_string()];
            args.extend(claude);
            plan("claude", args, false, true)
        }
    })
}

/// Starts a planned command. For `here` the caller must hand over the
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
    if plan.foreground {
        command.status().map_err(not_found)?;
        return Ok(());
    }
    if plan.detached {
        // Not waited for: the desktop app keeps it as long as it likes.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(not_found)?;
        return Ok(());
    }
    // tmux and osascript return as soon as the window is open.
    let output = command.stdin(Stdio::null()).output().map_err(not_found)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first = stderr.lines().next().unwrap_or("").trim();
        return Err(format!(
            "{} failed: {}",
            plan.program,
            crate::format::truncate(first, 80)
        ));
    }
    Ok(())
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

    const ID: &str = "0b6f1e2a-1111-4c3d-9e8f-aaaaaaaaaaaa";

    fn target(folder: &Path, fork: bool) -> Target<'_> {
        Target {
            id: ID,
            folder,
            name: "my-api",
            fork,
        }
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn here_runs_claude_in_the_session_folder_and_waits() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(Launcher::Here, &target(dir.path(), false)).unwrap();
        assert_eq!(plan.program, "claude");
        assert_eq!(plan.args, strings(&["--resume", ID]));
        assert_eq!(plan.cwd, dir.path());
        assert!(plan.foreground);

        let fork = plan_args(Launcher::Here, dir.path(), true);
        assert_eq!(fork, strings(&["--resume", ID, "--fork-session"]));
    }

    fn plan_args(launcher: Launcher, folder: &Path, fork: bool) -> Vec<String> {
        plan(launcher, &target(folder, fork)).unwrap().args
    }

    #[test]
    fn tmux_passes_every_argument_separately() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_str().unwrap();
        let plan = plan(Launcher::Tmux, &target(dir.path(), true)).unwrap();
        assert_eq!(plan.program, "tmux");
        assert_eq!(
            plan.args,
            strings(&[
                "new-window",
                "-c",
                folder,
                "-n",
                "my-api",
                "--",
                "claude",
                "--resume",
                ID,
                "--fork-session"
            ])
        );
        assert!(!plan.foreground);
    }

    #[test]
    fn terminal_and_iterm_run_a_quoted_cd_and_claude() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("it's a \"dir\"");
        std::fs::create_dir(&folder).unwrap();
        let q = shell_quote(folder.to_str().unwrap());
        let shell = format!("cd {q} && 'claude' '--resume' '{ID}'");

        let terminal = plan(Launcher::Terminal, &target(&folder, false)).unwrap();
        assert_eq!(terminal.program, "osascript");
        assert_eq!(terminal.args[0], "-e");
        assert_eq!(
            terminal.args[1],
            format!(
                "tell application \"Terminal\"\n    activate\n    do script {}\nend tell",
                applescript_string(&shell)
            )
        );

        let iterm = plan(Launcher::Iterm, &target(&folder, false)).unwrap();
        assert_eq!(iterm.program, "osascript");
        assert!(iterm.args[1].starts_with("tell application \"iTerm\""));
        assert!(iterm.args[1].contains(&format!("write text {}", applescript_string(&shell))));
    }

    #[test]
    fn desktop_starts_claude_desktop_detached() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(Launcher::Desktop, &target(dir.path(), false)).unwrap();
        assert_eq!(plan.program, "claude");
        assert_eq!(plan.args, strings(&["--desktop", "--resume", ID]));
        assert!(!plan.foreground);
        // Not in the allowlisted commands (docs/data-sources.md).
        assert!(super::plan(Launcher::Desktop, &target(dir.path(), true)).is_err());
    }

    #[test]
    fn applescript_launchers_refuse_folders_with_line_breaks() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a\nb");
        std::fs::create_dir(&folder).unwrap();
        assert!(plan(Launcher::Terminal, &target(&folder, false)).is_err());
        assert!(plan(Launcher::Iterm, &target(&folder, false)).is_err());
        // Argument-list launchers have no string to break.
        assert!(plan(Launcher::Tmux, &target(&folder, false)).is_ok());
    }

    #[test]
    fn rejects_an_id_that_is_not_a_uuid_and_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        for bad in [
            "",
            "abc",
            "0b6f1e2a-1111-4c3d-9e8f-aaaaaaaaaaa",
            "0b6f1e2a-1111-4c3d-9e8f-aaaaaaaaaaaz",
            "--help",
            "0b6f1e2a 1111-4c3d-9e8f-aaaaaaaaaaaa",
        ] {
            let t = Target {
                id: bad,
                folder: dir.path(),
                name: "x",
                fork: false,
            };
            assert!(plan(Launcher::Here, &t).is_err(), "{bad:?} accepted");
        }
        let gone = dir.path().join("gone");
        let err = plan(Launcher::Here, &target(&gone, false)).unwrap_err();
        assert!(err.starts_with("Folder no longer exists"), "{err}");
    }

    #[test]
    fn auto_picks_tmux_then_iterm_then_terminal_then_here() {
        let env = |tmux, term: Option<&str>, macos| Environment {
            in_tmux: tmux,
            term_program: term.map(String::from),
            macos,
        };
        assert_eq!(
            pick(OpenIn::Auto, &env(true, Some("iTerm.app"), true)),
            Launcher::Tmux
        );
        assert_eq!(
            pick(OpenIn::Auto, &env(false, Some("iTerm.app"), true)),
            Launcher::Iterm
        );
        assert_eq!(
            pick(OpenIn::Auto, &env(false, Some("Apple_Terminal"), true)),
            Launcher::Terminal
        );
        assert_eq!(pick(OpenIn::Auto, &env(false, None, false)), Launcher::Here);
        assert_eq!(
            pick(OpenIn::Desktop, &env(true, None, false)),
            Launcher::Desktop
        );
    }
}
