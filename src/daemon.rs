use anyhow::{Context, Result};
use nix::unistd::{fork, setsid, ForkResult};
use std::fs::File;
use std::os::fd::AsRawFd;

/// Double-fork to fully detach from the controlling terminal.
/// After this returns Ok, we are a daemon:
///   - new session (setsid)
///   - cannot reacquire a controlling TTY
///   - stdio redirected to /dev/null
///
/// MUST be called before creating any threads (i.e. before the tokio runtime starts).
pub fn daemonize() -> Result<()> {
    // First fork: parent exits, child becomes orphan reparented to init/launchd.
    match unsafe { fork() }.context("first fork")? {
        ForkResult::Parent { .. } => std::process::exit(0),
        ForkResult::Child => {}
    }

    // Become session leader.
    setsid().context("setsid")?;

    // Second fork: ensures we cannot reacquire a controlling TTY.
    match unsafe { fork() }.context("second fork")? {
        ForkResult::Parent { .. } => std::process::exit(0),
        ForkResult::Child => {}
    }

    // Redirect stdio to /dev/null. The caller is responsible for routing logs
    // via tracing-appender once the tokio runtime starts.
    let devnull = File::open("/dev/null").context("opening /dev/null")?;
    let raw = devnull.as_raw_fd();
    unsafe {
        if libc::dup2(raw, 0) < 0 {
            anyhow::bail!("dup2 stdin: {}", std::io::Error::last_os_error());
        }
        if libc::dup2(raw, 1) < 0 {
            anyhow::bail!("dup2 stdout: {}", std::io::Error::last_os_error());
        }
        if libc::dup2(raw, 2) < 0 {
            anyhow::bail!("dup2 stderr: {}", std::io::Error::last_os_error());
        }
    }
    Ok(())
}
