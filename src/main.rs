mod cli;
mod config;
mod daemon;
mod logtime;
mod providers;
mod runner;
mod state;

use anyhow::{Context, Result};
use clap::Parser;
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};
use tokio::signal::unix::{signal, SignalKind};
use tokio_cron_scheduler::JobScheduler;
use tracing::{error, info, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use cli::{Cli, Cmd};
use state::StateDir;

fn main() -> Result<()> {
    let cli = Cli::parse();

    // For `start`: daemonize BEFORE creating the tokio runtime, to avoid forking
    // while worker threads exist. All other subcommands just enter the runtime.
    if matches!(cli.cmd, Cmd::Start) {
        return start_blocking(&cli);
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async_dispatch(cli))
}

fn start_blocking(cli: &Cli) -> Result<()> {
    let state = StateDir::resolve(cli.global.state_dir.as_deref())?;
    if let Some(pid) = state.read_pid()? {
        if StateDir::is_alive(pid) {
            anyhow::bail!(
                "already running with PID {} ({})",
                pid,
                state.pid_file.display()
            );
        }
        warn!("stale pid file found; removing");
        state.remove_pid();
    }
    daemon::daemonize()?;

    // After daemonize, stdio is /dev/null. The runtime + file-based logging are
    // set up inside `run` so logs land in state.log_file, not in the void.
    // The PID file is also written inside `run` so the launchd-managed `run`
    // command gets the same status/reload affordances as the self-daemonized
    // `start` command.
    let config_path = state::resolve_config_path(cli.global.config.as_deref(), &state);
    let state_dir_str = cli.global.state_dir.clone();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let _ = state_dir_str; // suppress unused warning if any
        run(config_path.to_string_lossy().into_owned(), state).await
    })
}

async fn async_dispatch(cli: Cli) -> Result<()> {
    let state = StateDir::resolve(cli.global.state_dir.as_deref())?;
    let config_path = state::resolve_config_path(cli.global.config.as_deref(), &state);

    match cli.cmd {
        Cmd::Validate => validate(&config_path),
        Cmd::Once => run_once(&config_path).await,
        Cmd::Run => run(config_path.to_string_lossy().into_owned(), state).await,
        Cmd::Stop => stop(&state).await,
        Cmd::Status => status(&state).await,
        Cmd::Reload => reload_cmd(&state),
        Cmd::Logs { follow, lines } => logs_cmd(&state, follow, lines),
        Cmd::Start => unreachable!("handled in main()"),
    }
}

fn validate(config_path: &PathBuf) -> Result<()> {
    let cfg = config::Config::load(config_path)?;
    println!(
        "config OK: {} plan(s) loaded from {} (timezone: {})",
        cfg.plans.len(),
        config_path.display(),
        cfg.timezone
    );
    for p in &cfg.plans {
        let cron = p.cron.as_deref().unwrap_or(&cfg.default_cron);
        println!(
            "  - {:28} {:9} {:46} {:28} cron={}",
            p.name,
            format!("{:?}", p.provider).to_lowercase(),
            p.url,
            p.model,
            cron
        );
    }
    Ok(())
}

/// Run each plan in config exactly once and print a per-plan result line.
/// Exit 0 if all plans succeeded, exit 1 if any failed. Intended for smoke
/// testing config.yaml end-to-end (URLs, keys, models, network) without
/// entering cron scheduling.
async fn run_once(config_path: &PathBuf) -> Result<()> {
    let cfg = config::Config::load(config_path)
        .with_context(|| format!("loading config {}", config_path.display()))?;

    let total = cfg.plans.len();
    let mut ok_count = 0usize;
    let mut fail_count = 0usize;

    for plan in &cfg.plans {
        let started = Instant::now();
        let elapsed_ms = started.elapsed().as_millis();
        let provider = format!("{:?}", plan.provider).to_lowercase();
        match providers::refresh(plan).await {
            Ok(text) => {
                ok_count += 1;
                let trimmed = text.trim();
                let preview: String = if trimmed.chars().count() > 200 {
                    let t: String = trimmed.chars().take(200).collect();
                    format!("{}…", t)
                } else {
                    trimmed.to_string()
                };
                println!(
                    "[ok]   {:28}  {:9}  {:>6}ms  {}",
                    plan.name, provider, elapsed_ms, preview
                );
            }
            Err(e) => {
                fail_count += 1;
                let msg = format!("{e:#}").replace('\n', " ");
                println!(
                    "[fail] {:28}  {:9}  {:>6}ms  {}",
                    plan.name, provider, elapsed_ms, msg
                );
            }
        }
    }

    println!(
        "\n{} plan(s) tested: {} ok, {} failed",
        total, ok_count, fail_count
    );

    if fail_count > 0 {
        std::process::exit(1);
    }
    Ok(())
}

async fn run(config_path: String, state: StateDir) -> Result<()> {
    // Logging must come up before the real config load so that a bad config
    // still gets reported into the log file. Read the timezone separately here
    // and fall back to UTC if it is unusable; `run_inner` then loads the config
    // again and reports the actual error.
    let log_tz = config::Config::load(&config_path)
        .ok()
        .and_then(|c| config::parse_timezone(&c.timezone).ok())
        .unwrap_or_else(|| chrono::FixedOffset::east_opt(0).expect("UTC offset is always valid"));
    let _guard = init_logging(&state, log_tz)?;
    let pid = std::process::id();
    state.write_pid(Pid::from_raw(pid as i32))?;

    let result = run_inner(&config_path, &state).await;

    // Always clean up the PID file we wrote above, regardless of whether we got
    // here via `start` (self-daemonized) or `run` (launchd-managed). For `run`
    // the launchd KeepAlive rules decide whether the process gets restarted, but
    // either way a stale PID file would mislead `status` and `reload`.
    state.remove_pid();

    if let Err(e) = &result {
        error!("{e:#}");
    }
    result
}

async fn run_inner(config_path: &str, _state: &StateDir) -> Result<()> {
    let cfg = config::Config::load(config_path)
        .with_context(|| format!("loading config {}", config_path))?;
    info!("loaded config: {} plan(s)", cfg.plans.len());

    let sched: Arc<StdMutex<JobScheduler>> =
        Arc::new(StdMutex::new(build_and_start(config_path).await?));

    let mut sigterm = signal(SignalKind::terminate()).context("installing SIGTERM handler")?;
    let mut sighup = signal(SignalKind::hangup()).context("installing SIGHUP handler")?;

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                info!("SIGINT received; shutting down");
                break;
            }
            _ = sigterm.recv() => {
                info!("SIGTERM received; shutting down");
                break;
            }
            _ = sighup.recv() => {
                info!("SIGHUP received; reloading config");
                match build_and_start(config_path).await {
                    Ok(new_sched) => {
                        let mut old = {
                            let mut guard = sched.lock().expect("scheduler mutex poisoned");
                            std::mem::replace(&mut *guard, new_sched)
                        };
                        let _ = old.shutdown().await;
                        info!("reload complete");
                    }
                    Err(e) => error!("reload failed: {e:#}"),
                }
            }
        }
    }

    // Drop the std::sync::MutexGuard before awaiting shutdown (clippy::await_holding_lock).
    if let Ok(mutex) = Arc::try_unwrap(sched) {
        if let Ok(mut s) = mutex.into_inner() {
            let _ = s.shutdown().await;
        }
    }
    Ok(())
}

async fn build_and_start(config_path: &str) -> Result<JobScheduler> {
    let cfg = config::Config::load(config_path)?;
    let tz = config::parse_timezone(&cfg.timezone)?;
    info!("scheduler timezone: {}", cfg.timezone);
    let sched = JobScheduler::new().await.context("creating scheduler")?;
    for plan in &cfg.plans {
        let cron = plan
            .cron
            .clone()
            .unwrap_or_else(|| cfg.default_cron.clone());
        let plan_name = plan.name.clone();
        let plan = plan.clone();
        let job = runner::make_job(cron, plan, tz)
            .with_context(|| format!("building job for plan '{}'", plan_name))?;
        sched
            .add(job)
            .await
            .with_context(|| format!("scheduling plan '{}'", plan_name))?;
    }
    sched.start().await.context("starting scheduler")?;
    Ok(sched)
}

async fn stop(state: &StateDir) -> Result<()> {
    let pid = state
        .read_pid()?
        .with_context(|| format!("no pid file at {}", state.pid_file.display()))?;
    if !StateDir::is_alive(pid) {
        warn!("pid file present but process not alive; cleaning up");
        state.remove_pid();
        return Ok(());
    }
    println!("sending SIGTERM to PID {}", pid);
    kill(pid, Signal::SIGTERM).context("sending SIGTERM")?;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if !StateDir::is_alive(pid) {
            state.remove_pid();
            println!("stopped");
            return Ok(());
        }
    }
    anyhow::bail!("process did not exit within 10s")
}

async fn status(state: &StateDir) -> Result<()> {
    let pid = match state.read_pid()? {
        None => {
            println!("plan-refresher: not running");
            std::process::exit(3);
        }
        Some(p) => p,
    };
    if !StateDir::is_alive(pid) {
        println!(
            "plan-refresher: not running (stale pid file for PID {})",
            pid
        );
        state.remove_pid();
        std::process::exit(3);
    }
    let mtime = std::fs::metadata(&state.pid_file)?.modified()?;
    let uptime = mtime.elapsed().unwrap_or_default();
    println!("plan-refresher: running");
    println!("  PID:      {}", pid);
    println!("  PID file: {}", state.pid_file.display());
    println!("  Log file: {}", state.log_file.display());
    println!("  Uptime:   {}", format_duration(uptime.as_secs()));
    println!("  Config:   {}", state.dir.join("config.yaml").display());
    Ok(())
}

fn reload_cmd(state: &StateDir) -> Result<()> {
    let pid = state
        .read_pid()?
        .with_context(|| format!("no pid file at {}", state.pid_file.display()))?;
    if !StateDir::is_alive(pid) {
        anyhow::bail!("process not alive (stale pid file)");
    }
    kill(pid, Signal::SIGHUP).context("sending SIGHUP")?;
    println!("SIGHUP sent to PID {}", pid);
    Ok(())
}

fn logs_cmd(state: &StateDir, follow: bool, lines: usize) -> Result<()> {
    if !state.log_file.exists() {
        anyhow::bail!("log file not found: {}", state.log_file.display());
    }
    let mut cmd = std::process::Command::new("tail");
    cmd.arg("-n").arg(lines.to_string());
    if follow {
        cmd.arg("-F");
    }
    cmd.arg(&state.log_file);
    let status = cmd.status().context("spawning tail")?;
    std::process::exit(status.code().unwrap_or(1));
}

fn format_duration(s: u64) -> String {
    let d = s / 86400;
    let h = (s % 86400) / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if d > 0 {
        format!("{}d {}h {}m", d, h, m)
    } else if h > 0 {
        format!("{}h {}m {}s", h, m, sec)
    } else if m > 0 {
        format!("{}m {}s", m, sec)
    } else {
        format!("{}s", sec)
    }
}

fn init_logging(
    state: &StateDir,
    tz: chrono::FixedOffset,
) -> Result<tracing_appender::non_blocking::WorkerGuard> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&state.log_file)
        .with_context(|| format!("opening {}", state.log_file.display()))?;
    let (non_blocking, guard) = tracing_appender::non_blocking(file);

    // Stamp log lines in the cron timezone so they read as the same wall clock
    // the schedule fires on, instead of the UTC `Z` the default timer emits.
    let clock = logtime::LogClock::new(tz);

    // Always write to the state log file so `plan-refresher logs` works for both
    // self-daemonized `start` and launchd-managed `run`. Under launchd the file
    // log is the stable source of truth; stdout is still captured by launchd
    // but may be harder for users to discover.
    let file_layer = tracing_subscriber::fmt::layer()
        .with_writer(non_blocking)
        .with_timer(clock)
        .with_ansi(false);

    // For foreground/launchd modes also echo to stdout so `cargo run` and
    // `launchctl print` / `launchd.out.log` remain useful.
    let stdout_layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stdout)
        .with_timer(clock);

    tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stdout_layer)
        .init();
    Ok(guard)
}
