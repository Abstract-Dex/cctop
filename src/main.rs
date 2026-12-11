//! Command line parsing and dispatch. Each command lives in its own module;
//! this file only wires flags to them.

use anyhow::Result;
use cctop::launch::{self, Environment, OpenIn, Target};
use cctop::snapshot::short_id;
use cctop::snapshot::{Options, Poller, Snapshot, parse_since};
use cctop::{account, config_dir, doctor, output, ui};
use clap::{Parser, Subcommand};
use std::io::IsTerminal;
use std::path::PathBuf;
use std::time::Duration;

/// An htop-style monitor for the Claude Code sessions on this machine.
/// Not affiliated with Anthropic.
#[derive(Parser)]
#[command(name = "cctop", version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Print one snapshot as JSON and exit.
    #[arg(long)]
    json: bool,

    /// Claude config folder [default: $CLAUDE_CONFIG_DIR, else ~/.claude]
    #[arg(long, value_name = "PATH", global = true)]
    config_dir: Option<PathBuf>,

    /// Context window in tokens for every session, instead of detecting it.
    #[arg(long, value_name = "TOKENS", global = true)]
    window: Option<u64>,

    /// Show closed sessions active within this long (e.g. 30m, 24h, 7d), or `all`.
    #[arg(long, value_name = "DURATION", default_value = "24h", global = true,
          value_parser = |s: &str| parse_since(s).map(Since))]
    since: Since,

    /// Hide session names and folders (for screen sharing).
    #[arg(long, global = true)]
    private: bool,

    /// Where opened sessions run.
    #[arg(long, value_enum, default_value = "auto", global = true)]
    open_in: OpenIn,

    /// Seconds between refreshes of the live screen.
    #[arg(long, value_name = "SECONDS", default_value_t = 1.0)]
    interval: f64,
}

/// `--since` parsed: `None` means all history. A newtype because clap reads a
/// bare `Option<T>` field as "this flag is optional".
#[derive(Clone, Copy)]
struct Since(Option<Duration>);

#[derive(Subcommand)]
enum Command {
    /// Print the session table once and exit.
    List,
    /// Print what cctop detected: config folder, version, sign-in, counts.
    Doctor,
    /// Open one session with `claude --resume`, as Enter does, then exit.
    Open {
        /// The session id (a UUID).
        id: String,
        /// Open a fork of a running session instead (`--fork-session`).
        #[arg(long)]
        fork: bool,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let opts = Options {
        config_dir: config_dir::resolve(cli.config_dir.as_deref()),
        window: cli.window,
        since: cli.since.0,
    };
    let snapshot = || -> Snapshot {
        let mut snap = Poller::new().poll(&opts);
        if cli.private {
            snap.redact();
        }
        snap
    };

    match cli.command {
        _ if cli.json => println!("{}", output::json(&snapshot())),
        Some(Command::List) => {
            let color = std::io::stdout().is_terminal();
            print!(
                "{}",
                output::list(&snapshot(), color, &since_label(opts.since))
            );
        }
        Some(Command::Doctor) => {
            let snap = snapshot();
            let report = doctor::Report {
                snapshot: &snap,
                claude_version: account::claude_version(),
                sign_in: account::detect(&opts.config_dir, config_dir::home_dir().as_deref()),
                since_label: since_label(opts.since),
            };
            print!("{}", doctor::render(&report));
        }
        Some(Command::Open { id, fork }) => open(&opts, cli.open_in, cli.private, &id, fork)?,
        None => {
            if !std::io::stdout().is_terminal() {
                anyhow::bail!(
                    "the live screen needs a terminal; try `cctop list` or `cctop --json`"
                );
            }
            ui::run(ui::Settings {
                open_in: cli.open_in,
                interval: Duration::from_secs_f64(cli.interval.max(0.1)),
                private: cli.private,
                signed_in: account::detect(&opts.config_dir, config_dir::home_dir().as_deref())
                    != account::SignIn::NotSignedIn,
                since_label: since_label(opts.since),
                opts,
            })?;
        }
    }
    Ok(())
}

/// `cctop open <id>`: the same checks and launchers as Enter on the screen.
fn open(opts: &Options, open_in: OpenIn, private: bool, id: &str, fork: bool) -> Result<()> {
    if !launch::is_uuid(id) {
        anyhow::bail!("not a session id: {id}");
    }
    let all = Options {
        since: None,
        ..opts.clone()
    };
    let snapshot = Poller::new().poll(&all);
    let Some(session) = snapshot.sessions.iter().find(|s| s.id == id) else {
        anyhow::bail!("no session with id {id} in {}", opts.config_dir.display());
    };
    let name = if private { short_id(id) } else { &session.name };
    if session.running && !fork {
        let pid = session
            .pid
            .map(|p| format!(" (pid {p})"))
            .unwrap_or_default();
        anyhow::bail!(
            "{name} is running{pid}. Run `cctop open {id} --fork` to open a fork instead."
        );
    }
    if !session.running && fork {
        anyhow::bail!("{name} is not running; open it without --fork");
    }
    let Some(folder) = session.folder.as_deref() else {
        anyhow::bail!("the folder of {name} is unknown");
    };
    let launcher = launch::pick(open_in, &Environment::current());
    let target = Target {
        id,
        folder: folder.as_ref(),
        name,
        fork,
    };
    let plan = launch::plan(launcher, &target).map_err(anyhow::Error::msg)?;
    launch::start(&plan).map_err(anyhow::Error::msg)?;
    if !plan.foreground {
        let what = if fork {
            format!("a fork of {name}")
        } else {
            name.to_string()
        };
        println!("Opened {what} {}", launcher.place());
    }
    Ok(())
}

/// "in the last 24h" or "in all history", for messages about closed sessions.
fn since_label(since: Option<Duration>) -> String {
    match since {
        None => "in all history".to_string(),
        Some(d) => {
            let s = d.as_secs();
            let text = if s % 86_400 == 0 && s >= 2 * 86_400 {
                format!("{}d", s / 86_400)
            } else if s % 3_600 == 0 {
                format!("{}h", s / 3_600)
            } else if s % 60 == 0 {
                format!("{}m", s / 60)
            } else {
                format!("{s}s")
            };
            format!("in the last {text}")
        }
    }
}
