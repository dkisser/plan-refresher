use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "plan-refresher",
    about = "Cron-driven refresher that pings Anthropic / OpenAI endpoints to keep coding-plan quotas warm",
    version
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalOpts,

    #[command(subcommand)]
    pub cmd: Cmd,
}

#[derive(Debug, Args)]
pub struct GlobalOpts {
    /// Path to YAML config file.
    /// Default: <state_dir>/config.yaml (i.e. ~/.plan-refresher/config.yaml).
    /// Pass an explicit path to use a different location, e.g. for `cargo run` development.
    #[arg(long, global = true)]
    pub config: Option<String>,

    /// Override state directory for PID + log files + default config location
    /// (env: PLAN_REFRESHER_STATE_DIR; default: $HOME/.plan-refresher)
    #[arg(long, global = true, env = "PLAN_REFRESHER_STATE_DIR")]
    pub state_dir: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum Cmd {
    /// Parse config and exit (exit 0 if OK, 1 otherwise)
    Validate,
    /// Run each plan once in the foreground, then exit (exit 0 if all ok, 1 if any failed).
    /// Exercises the full refresh chain against config.yaml without entering cron scheduling.
    Once,
    /// Run in the foreground (intended for launchd / systemd / cargo run)
    Run,
    /// Daemonize: double-fork, write PID, write log, return
    Start,
    /// Send SIGTERM and wait for clean shutdown
    Stop,
    /// Print status; exit 3 if not running
    Status,
    /// Send SIGHUP to reload config
    Reload,
    /// Tail the log file (`-f` to follow)
    Logs {
        /// Follow (like `tail -F`)
        #[arg(short, long)]
        follow: bool,
        /// Number of lines to show
        #[arg(short = 'n', long, default_value = "50")]
        lines: usize,
    },
}
