use anyhow::{Context, Result};
use nix::sys::signal::kill;
use nix::unistd::Pid;
use std::io::Write;
use std::path::PathBuf;

pub struct StateDir {
    pub dir: PathBuf,
    pub pid_file: PathBuf,
    pub log_file: PathBuf,
}

impl StateDir {
    pub fn resolve(override_dir: Option<&str>) -> Result<Self> {
        let dir = match override_dir {
            Some(s) => PathBuf::from(s),
            None => {
                let home = std::env::var("HOME").context("HOME not set; pass --state-dir")?;
                PathBuf::from(home).join(".plan-refresher")
            }
        };
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("creating state dir {}", dir.display()))?;
        Ok(Self {
            pid_file: dir.join("plan-refresher.pid"),
            log_file: dir.join("plan-refresher.log"),
            dir,
        })
    }

    pub fn write_pid(&self, pid: Pid) -> Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&self.pid_file)
            .with_context(|| format!("opening {}", self.pid_file.display()))?;
        writeln!(f, "{}", pid)?;
        Ok(())
    }

    pub fn read_pid(&self) -> Result<Option<Pid>> {
        match std::fs::read_to_string(&self.pid_file) {
            Ok(s) => {
                let pid: i32 = s.trim().parse().context("parsing pid file")?;
                Ok(Some(Pid::from_raw(pid)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => {
                Err(anyhow::Error::from(e).context(format!("reading {}", self.pid_file.display())))
            }
        }
    }

    pub fn remove_pid(&self) {
        let _ = std::fs::remove_file(&self.pid_file);
    }

    /// Liveness check: does the process exist? (kill with signal 0)
    pub fn is_alive(pid: Pid) -> bool {
        kill(pid, None).is_ok()
    }
}

/// Resolve the config path: explicit flag wins, otherwise `<state_dir>/config.yaml`.
pub fn resolve_config_path(explicit: Option<&str>, state: &StateDir) -> PathBuf {
    match explicit {
        Some(s) => PathBuf::from(s),
        None => state.dir.join("config.yaml"),
    }
}
