//! systemd's watchdog (decisions/2026-12-01-watchdog-catches-a-wedged-server.md).
//! A server that is running but wedged answers no one and never exits, so
//! `Restart=always` alone never restarts it: on 2026-12-01 a deadlock on
//! the state lock kept production down for 25 minutes while every check
//! said it was fine. With `WatchdogSec=` in its unit, systemd starts the
//! server with `WATCHDOG_USEC`, and restarts it (with a core dump of the
//! stuck threads) when it stops hearing `WATCHDOG=1`. A thread of its own
//! sends it only after the state lock was read and the async runtime ran a
//! task, so a wedged lock or runtime goes quiet and is restarted.

use crate::kernel::Kernel;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// How many times per systemd interval the watchdog is fed: one slow
/// check is not yet a restart.
const FEEDS_PER_INTERVAL: u32 = 3;
/// How long the async runtime has to run a trivial task before it counts
/// as wedged.
const RUNTIME_ANSWER_SECS: Duration = Duration::from_secs(10);

/// systemd's watchdog, from the environment it starts the server with:
/// read once at startup and passed in (logic never reads the environment).
#[derive(Clone, Debug)]
pub struct Systemd {
    /// `NOTIFY_SOCKET`: a path, or an abstract name after `@`.
    pub socket: String,
    /// `WATCHDOG_USEC`: systemd restarts the server after this long unfed.
    pub interval: Duration,
}

impl Systemd {
    /// The watchdog this process is under, if its unit sets one.
    pub fn from_process() -> Option<Systemd> {
        let socket = std::env::var("NOTIFY_SOCKET").ok()?;
        let usec: u64 = std::env::var("WATCHDOG_USEC").ok()?.parse().ok()?;
        // Set for a process that is not the one the watchdog is for, such as a child.
        if let Ok(pid) = std::env::var("WATCHDOG_PID") {
            if pid.parse::<u32>().ok()? != std::process::id() {
                return None;
            }
        }
        Some(Systemd { socket, interval: Duration::from_micros(usec) })
    }
}

/// The running watchdog: told the kernel once it has booted. Until then it
/// is fed unchecked, so a long boot is not a restart.
#[derive(Clone, Default)]
pub struct Watch {
    kernel: Arc<OnceLock<Arc<Kernel>>>,
}

impl Watch {
    pub fn kernel(&self, k: Arc<Kernel>) {
        let _ = self.kernel.set(k);
    }
}

/// Start feeding systemd's watchdog, when the unit sets one.
pub fn start(systemd: Option<Systemd>, rt: tokio::runtime::Handle) -> Watch {
    let watch = Watch::default();
    let Some(sd) = systemd else { return watch };
    tracing::info!("systemd watchdog every {:?}", sd.interval);
    let kernel = watch.kernel.clone();
    let alive = move || {
        // Booting, here or after an update replaced this process: fed
        // unchecked, so a slow start is never a restart.
        let Some(k) = kernel.get() else { return true };
        // Blocks for as long as the state lock is wedged: no feed.
        k.read(|_| ());
        runtime_answers(&rt, RUNTIME_ANSWER_SECS)
    };
    let spawned = std::thread::Builder::new().name("watchdog".into()).spawn(move || feed(&sd, alive));
    if let Err(e) = spawned {
        tracing::error!("systemd watchdog: start its thread: {e}");
    }
    watch
}

/// Feed the watchdog after each check that finds the server alive.
fn feed(sd: &Systemd, alive: impl Fn() -> bool) {
    let every = sd.interval / FEEDS_PER_INTERVAL;
    loop {
        feed_once(sd, &alive);
        std::thread::sleep(every);
    }
}

/// One check, and the feed when it finds the server alive. Whether it fed.
pub(crate) fn feed_once(sd: &Systemd, alive: &impl Fn() -> bool) -> bool {
    if !alive() {
        tracing::error!("systemd watchdog: the async runtime did not run a task in {RUNTIME_ANSWER_SECS:?}");
        return false;
    }
    match notify(&sd.socket, "WATCHDOG=1") {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("systemd watchdog: {e}");
            false
        }
    }
}

/// Whether the runtime runs a trivial task within `within`.
pub(crate) fn runtime_answers(rt: &tokio::runtime::Handle, within: Duration) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    rt.spawn(async move {
        let _ = tx.send(());
    });
    rx.recv_timeout(within).is_ok()
}

/// Send `msg` to systemd's notify socket.
pub(crate) fn notify(socket: &str, msg: &str) -> std::io::Result<()> {
    let sock = std::os::unix::net::UnixDatagram::unbound()?;
    match socket.strip_prefix('@') {
        #[cfg(target_os = "linux")]
        Some(name) => {
            use std::os::linux::net::SocketAddrExt;
            let addr = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes())?;
            sock.send_to_addr(msg.as_bytes(), &addr)?;
        }
        #[cfg(not(target_os = "linux"))]
        Some(_) => return Err(std::io::Error::other("abstract notify sockets are Linux only")),
        None => {
            sock.send_to(msg.as_bytes(), socket)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "watchdog_tests.rs"]
mod tests;
