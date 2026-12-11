//! Builds the command each launcher would run (ADR-0006): one small
//! function per launcher, after checking the session id and folder. Nothing
//! here starts a process, so tests check the exact command instead.

use super::quote::window_name;
use super::{Launcher, applescript_string, is_uuid, shell_quote};
use std::path::{Path, PathBuf};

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
    /// Privacy mode: error messages leave out the folder path.
    pub private: bool,
}

/// How cctop waits for a started command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// cctop hands over the terminal and waits until it exits (`here`).
    Foreground,
    /// Returns once the new window is open (tmux, osascript).
    UntilOpened,
    /// Started and left running; cctop does not wait (`desktop`).
    Detached,
}

/// A command ready to start.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub mode: Mode,
}

/// Builds the command a launcher would run, after checking the id is a UUID
/// and the folder exists. Errors are short messages for the status line.
pub fn plan(launcher: Launcher, target: &Target) -> Result<Plan, String> {
    if !is_uuid(target.id) {
        return Err(format!("Not a session id: {}", target.id));
    }
    if !target.folder.is_dir() {
        return Err(match target.private {
            true => "Folder no longer exists".to_string(),
            false => format!("Folder no longer exists: {}", target.folder.display()),
        });
    }
    let folder = target
        .folder
        .to_str()
        .ok_or("Folder name is not valid UTF-8")?;
    let mut claude = vec!["--resume".to_string(), target.id.to_string()];
    if target.fork {
        claude.push("--fork-session".to_string());
    }
    let (program, args, mode) = match launcher {
        Launcher::Here => here(claude),
        Launcher::Tmux => tmux(folder, target.name, claude),
        Launcher::Terminal => terminal(folder, &claude)?,
        Launcher::Iterm => iterm(folder, &claude)?,
        Launcher::Ghostty => ghostty(folder, claude),
        Launcher::Rex => rex(folder, &claude)?,
        Launcher::Desktop => desktop(target.fork, claude)?,
    };
    Ok(Plan {
        program: program.to_string(),
        args,
        cwd: target.folder.to_path_buf(),
        mode,
    })
}

type Command3 = (&'static str, Vec<String>, Mode);

/// `claude --resume <id>` in place of cctop.
fn here(claude: Vec<String>) -> Command3 {
    ("claude", claude, Mode::Foreground)
}

/// A new tmux window. With more than one argument after `--`, tmux runs the
/// command directly rather than through a shell.
fn tmux(folder: &str, name: &str, claude: Vec<String>) -> Command3 {
    let mut args: Vec<String> = [
        "new-window",
        "-c",
        folder,
        "-n",
        &window_name(name),
        "--",
        "claude",
    ]
    .map(String::from)
    .to_vec();
    args.extend(claude);
    ("tmux", args, Mode::UntilOpened)
}

/// A new Terminal.app window running `cd <folder> && claude …`.
fn terminal(folder: &str, claude: &[String]) -> Result<Command3, String> {
    let script = format!(
        "tell application \"Terminal\"\n    activate\n    do script {}\nend tell",
        applescript_string(&cd_and_claude(folder, claude)?)
    );
    Ok((
        "osascript",
        vec!["-e".to_string(), script],
        Mode::UntilOpened,
    ))
}

/// A new iTerm2 window running `cd <folder> && claude …`.
fn iterm(folder: &str, claude: &[String]) -> Result<Command3, String> {
    let script = format!(
        "tell application \"iTerm\"\n    activate\n    set newWindow to (create window with default profile)\n    tell current session of newWindow to write text {}\nend tell",
        applescript_string(&cd_and_claude(folder, claude)?)
    );
    Ok((
        "osascript",
        vec!["-e".to_string(), script],
        Mode::UntilOpened,
    ))
}

/// A new Ghostty window. Ghostty 1.2 on macOS has no AppleScript and its
/// `+new-window` action is Linux-only, so this uses `open -na` (a new Ghostty
/// process) with `-e`. Every argument stays separate: no shell string. The
/// command gets the user's login PATH, checked on Ghostty 1.2.3.
fn ghostty(folder: &str, claude: Vec<String>) -> Command3 {
    let mut args: Vec<String> = ["-na", "Ghostty.app", "--args"].map(String::from).to_vec();
    args.push(format!("--working-directory={folder}"));
    args.extend(["-e", "claude"].map(String::from));
    args.extend(claude);
    ("open", args, Mode::UntilOpened)
}

/// A new Rex tab, through Rex's AppleScript `run command … at <folder>`.
/// Rex runs the command line in the user's shell, so its words are quoted
/// with `shell_quote`; the folder is a separate AppleScript string.
fn rex(folder: &str, claude: &[String]) -> Result<Command3, String> {
    refuse_line_breaks(folder)?;
    let mut words = vec![shell_quote("claude")];
    words.extend(claude.iter().map(|a| shell_quote(a)));
    let script = format!(
        "tell application \"Rex\"\n    activate\n    run command {} at {}\nend tell",
        applescript_string(&words.join(" ")),
        applescript_string(folder)
    );
    Ok((
        "osascript",
        vec!["-e".to_string(), script],
        Mode::UntilOpened,
    ))
}

/// `claude --desktop --resume <id>`, left running.
fn desktop(fork: bool, claude: Vec<String>) -> Result<Command3, String> {
    if fork {
        // `--desktop` with `--fork-session` is not an allowlisted command.
        return Err("Forking into the desktop app is not supported; use another --open-in".into());
    }
    let mut args = vec!["--desktop".to_string()];
    args.extend(claude);
    Ok(("claude", args, Mode::Detached))
}

/// The shell line the AppleScript launchers type into a new window, every
/// word quoted with `shell_quote`.
fn cd_and_claude(folder: &str, claude: &[String]) -> Result<String, String> {
    refuse_line_breaks(folder)?;
    let mut words = vec![shell_quote("claude")];
    words.extend(claude.iter().map(|a| shell_quote(a)));
    Ok(format!("cd {} && {}", shell_quote(folder), words.join(" ")))
}

/// The AppleScript launchers put the folder inside a string the new window
/// types into a shell; a line break there would end the command early.
/// Refuse rather than reason about it.
fn refuse_line_breaks(folder: &str) -> Result<(), String> {
    if folder.chars().any(char::is_control) {
        return Err("Folder name has a line break; use --open-in here or tmux".to_string());
    }
    Ok(())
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
            private: false,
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
        assert_eq!(plan.mode, Mode::Foreground);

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
        assert_ne!(plan.mode, Mode::Foreground);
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
    fn applescript_launchers_quote_hostile_folder_names() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(r#"a b 'q' "d" \b $(echo pwned) `id`"#);
        std::fs::create_dir(&folder).unwrap();
        let folder_str = folder.to_str().unwrap();
        // The shell line, as AppleScript will hand it to the new window: every
        // word single-quoted, so `$(…)` and backticks stay literal.
        let shell = format!(
            "cd {} && 'claude' '--resume' '{ID}'",
            shell_quote(folder_str)
        );
        for launcher in [Launcher::Terminal, Launcher::Iterm] {
            let script = &plan(launcher, &target(&folder, false)).unwrap().args[1];
            assert!(script.contains(&applescript_string(&shell)), "{script}");
        }
        // And that line, run by sh, cds into exactly that folder.
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("cd {} && pwd -P", shell_quote(folder_str)))
            .output()
            .unwrap();
        let expected = folder.canonicalize().unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim_end(),
            expected.to_str().unwrap()
        );
    }

    #[test]
    fn ghostty_opens_a_new_window_through_open_with_separate_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a b 'q' $(x)");
        std::fs::create_dir(&folder).unwrap();
        let plan = plan(Launcher::Ghostty, &target(&folder, true)).unwrap();
        assert_eq!(plan.program, "open");
        let workdir = format!("--working-directory={}", folder.to_str().unwrap());
        assert_eq!(
            plan.args,
            strings(&[
                "-na",
                "Ghostty.app",
                "--args",
                &workdir,
                "-e",
                "claude",
                "--resume",
                ID,
                "--fork-session"
            ])
        );
        assert_eq!(plan.mode, Mode::UntilOpened);
    }

    #[test]
    fn rex_runs_the_quoted_command_in_a_new_tab_at_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join(r#"it's "x" \ $(y)"#);
        std::fs::create_dir(&folder).unwrap();
        let plan = plan(Launcher::Rex, &target(&folder, false)).unwrap();
        assert_eq!(plan.program, "osascript");
        let command = format!("'claude' '--resume' '{ID}'");
        assert_eq!(
            plan.args,
            strings(&[
                "-e",
                &format!(
                    "tell application \"Rex\"\n    activate\n    run command {} at {}\nend tell",
                    applescript_string(&command),
                    applescript_string(folder.to_str().unwrap())
                ),
            ])
        );
        let line_break = dir.path().join("a\nb");
        std::fs::create_dir(&line_break).unwrap();
        assert!(super::plan(Launcher::Rex, &target(&line_break, false)).is_err());
    }

    #[test]
    fn desktop_starts_claude_desktop_detached() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan(Launcher::Desktop, &target(dir.path(), false)).unwrap();
        assert_eq!(plan.program, "claude");
        assert_eq!(plan.args, strings(&["--desktop", "--resume", ID]));
        assert_ne!(plan.mode, Mode::Foreground);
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
                private: false,
            };
            assert!(plan(Launcher::Here, &t).is_err(), "{bad:?} accepted");
        }
        let gone = dir.path().join("gone");
        let err = plan(Launcher::Here, &target(&gone, false)).unwrap_err();
        assert!(err.starts_with("Folder no longer exists"), "{err}");
        assert!(err.contains("gone"), "names the folder: {err}");
        let private = Target {
            private: true,
            ..target(&gone, false)
        };
        let err = plan(Launcher::Here, &private).unwrap_err();
        assert_eq!(
            err, "Folder no longer exists",
            "privacy mode hides the path"
        );
    }
}
