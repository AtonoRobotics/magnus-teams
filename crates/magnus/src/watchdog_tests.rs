use super::{feed_once, notify, runtime_answers, Systemd};
use std::os::unix::net::UnixDatagram;
use std::time::Duration;

const WAIT_MS: Duration = Duration::from_millis(500);
const RUNTIME_WAIT_MS: Duration = Duration::from_millis(300);

/// A notify socket like systemd's, and the watchdog pointed at it.
fn systemd() -> (tempfile::TempDir, UnixDatagram, Systemd) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notify");
    let sock = UnixDatagram::bind(&path).unwrap();
    sock.set_read_timeout(Some(WAIT_MS)).unwrap();
    (dir, sock, Systemd { socket: path.to_string_lossy().into(), interval: WAIT_MS })
}

fn heard(sock: &UnixDatagram) -> Option<String> {
    let mut buf = [0u8; 64];
    sock.recv(&mut buf).ok().map(|n| String::from_utf8_lossy(&buf[..n]).into_owned())
}

#[test]
fn an_alive_server_feeds_the_watchdog() {
    let (_dir, sock, sd) = systemd();
    assert!(feed_once(&sd, &|| true));
    assert_eq!(heard(&sock).as_deref(), Some("WATCHDOG=1"));
}

/// A server whose check fails sends nothing, so systemd restarts it.
#[test]
fn a_wedged_server_does_not_feed_the_watchdog() {
    let (_dir, sock, sd) = systemd();
    assert!(!feed_once(&sd, &|| false));
    assert_eq!(heard(&sock), None);
}

#[test]
fn notify_reaches_an_abstract_socket() {
    use std::os::linux::net::SocketAddrExt;
    let name = format!("magnus-watchdog-test-{}", std::process::id());
    let addr = std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    let sock = UnixDatagram::bind_addr(&addr).unwrap();
    sock.set_read_timeout(Some(WAIT_MS)).unwrap();
    notify(&format!("@{name}"), "WATCHDOG=1").unwrap();
    assert_eq!(heard(&sock).as_deref(), Some("WATCHDOG=1"));
}

#[test]
fn a_running_runtime_answers() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
    assert!(runtime_answers(rt.handle(), RUNTIME_WAIT_MS));
}

/// Every worker blocked, as in the 2026-12-01 deadlock: no task runs.
#[test]
fn a_runtime_with_every_worker_blocked_does_not_answer() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).build().unwrap();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    rt.spawn(async move {
        let _ = wait.recv();
    });
    assert!(!runtime_answers(rt.handle(), RUNTIME_WAIT_MS));
    release.send(()).unwrap();
}
