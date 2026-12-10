//! The person's screen, mouse and keyboard, used when a task asks
//! (decisions/2026-12-03-magnus-uses-the-persons-computer.md). A look is a
//! picture of the main screen, made small enough to send; a click or a
//! scroll names a point in the last picture, so it lands where the agent
//! saw. Each action answers with a new picture, so the agent sees what it
//! did. Windows is driven directly; Linux through xdotool (or ydotool);
//! macOS through its own scripting.
mod keys;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod picture;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

use anyhow::{bail, Context, Result};
use base64::Engine;
use keys::Chord;
use picture::Picture;
use serde_json::Value;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// After acting, how long the screen is given to show it before the picture.
const SETTLE_MS: Duration = Duration::from_millis(400);
/// The most wheel notches one scroll turns.
const MAX_SCROLL_NOTCHES: i64 = 30;
/// Input this close after the agent's own counts as the agent's.
const OWN_INPUT_SLACK_SECS: Duration = Duration::from_secs(1);
/// The most characters one type action sends.
const MAX_TYPE_CHARS: usize = 4000;

/// The last picture's size, and the screen's in pixels: a point in the
/// picture is a share of the screen, which each system turns into its own
/// units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shot {
    pub width: u32,
    pub height: u32,
    pub screen_width: u32,
    pub screen_height: u32,
}

static LAST_SHOT: Mutex<Option<Shot>> = Mutex::new(None);
static OWN_INPUT: Mutex<Option<Instant>> = Mutex::new(None);

fn last_shot() -> Option<Shot> {
    *LAST_SHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn acted() {
    *OWN_INPUT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
}

/// Whether the last input the system saw, `idle` ago, was the agent's own:
/// its own clicks and keys do not count as the person using the computer.
pub(crate) fn last_input_was_ours(idle: Duration) -> bool {
    OWN_INPUT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some_and(|at| at.elapsed() <= idle + OWN_INPUT_SLACK_SECS)
}

/// A point in the last picture, as shares of the screen across and down.
pub(crate) fn share(shot: Option<Shot>, x: i64, y: i64) -> Result<(f64, f64)> {
    let Some(s) = shot else { bail!("there is no picture of the screen yet to point in: look at the screen first") };
    if x < 0 || y < 0 || x >= i64::from(s.width) || y >= i64::from(s.height) {
        bail!("({x}, {y}) is outside the {}x{} picture", s.width, s.height);
    }
    Ok(((x as f64 + 0.5) / f64::from(s.width), (y as f64 + 0.5) / f64::from(s.height)))
}

/// One action on the screen, in each system's terms.
#[derive(Debug, PartialEq)]
pub(crate) enum Act {
    Click { at: (f64, f64), button: Button, double: bool },
    Type(String),
    Keys(Vec<Chord>),
    Scroll { at: (f64, f64), down: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Button {
    Left,
    Right,
    Middle,
}

/// What a job asks done, read against the last picture.
pub(crate) fn read_act(op: &str, job: &Value, shot: Option<Shot>) -> Result<Act> {
    let n = |k: &str| job[k].as_i64().with_context(|| format!("{k} is required"));
    Ok(match op {
        "click" => {
            let button = match job["button"].as_str().unwrap_or("left") {
                "left" => Button::Left,
                "right" => Button::Right,
                "middle" => Button::Middle,
                other => bail!("there is no {other} button"),
            };
            Act::Click { at: share(shot, n("x")?, n("y")?)?, button, double: job["double"] == true }
        }
        "type" => {
            let text = job["text"].as_str().context("text is required")?;
            if text.chars().count() > MAX_TYPE_CHARS {
                bail!("type sends at most {MAX_TYPE_CHARS} characters at a time");
            }
            Act::Type(text.to_string())
        }
        "key" => Act::Keys(keys::parse(job["keys"].as_str().context("keys is required")?)?),
        "scroll" => Act::Scroll { at: share(shot, n("x")?, n("y")?)?, down: n("down")?.clamp(-MAX_SCROLL_NOTCHES, MAX_SCROLL_NOTCHES) },
        other => bail!("unknown action {other}"),
    })
}

/// A picture of the main screen, with what its points are.
pub async fn look() -> Result<String> {
    let screen = tokio::task::spawn_blocking(grab).await.context("the screen could not be read")??;
    let small = picture::fit(&screen);
    let jpeg = picture::jpeg(&small)?;
    let shot = Shot { width: small.width, height: small.height, screen_width: screen.width, screen_height: screen.height };
    *LAST_SHOT.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(shot);
    Ok(format!(
        "The main screen as a {}x{} picture of its {}x{} pixels. A click or a scroll names a point in this picture.\n{}{}",
        shot.width,
        shot.height,
        shot.screen_width,
        shot.screen_height,
        magnus_local_proto::IMAGE,
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    ))
}

/// Carries out a click, typing, keys or a scroll, then looks again.
pub async fn act(op: &str, job: &Value) -> Result<String> {
    let shot = last_shot();
    let act = read_act(op, job, shot)?;
    let screen = shot.map(|s| (s.screen_width, s.screen_height)).unwrap_or_default();
    tokio::task::spawn_blocking(move || perform(&act, screen)).await.context("the action could not be carried out")??;
    acted();
    tokio::time::sleep(SETTLE_MS).await;
    look().await
}

#[cfg(target_os = "windows")]
fn grab() -> Result<Picture> {
    windows::grab()
}

#[cfg(target_os = "windows")]
fn perform(act: &Act, _screen: (u32, u32)) -> Result<()> {
    windows::perform(act)
}

#[cfg(target_os = "linux")]
fn grab() -> Result<Picture> {
    linux::grab()
}

#[cfg(target_os = "linux")]
fn perform(act: &Act, screen: (u32, u32)) -> Result<()> {
    linux::perform(act, screen)
}

#[cfg(target_os = "macos")]
fn grab() -> Result<Picture> {
    macos::grab()
}

#[cfg(target_os = "macos")]
fn perform(act: &Act, _screen: (u32, u32)) -> Result<()> {
    macos::perform(act)
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn grab() -> Result<Picture> {
    bail!("this system's screen cannot be read")
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn perform(_: &Act, _: (u32, u32)) -> Result<()> {
    bail!("this system's mouse and keyboard cannot be used")
}

/// Maximum time a screen capture or OS input subprocess may run before being killed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) const CONTROL_TIMEOUT_SECS: Duration = Duration::from_secs(20);
/// Poll interval while waiting for a bounded OS control subprocess.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const SUBPROCESS_POLL_MS: Duration = Duration::from_millis(25);
/// Maximum bytes kept from stdout or stderr of an OS control subprocess.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const MAX_CONTROL_OUTPUT_BYTES: usize = 1024 * 1024;
/// Chunk size when draining child stdout/stderr pipes.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const PIPE_CHUNK_BYTES: usize = 8192;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn drain_pipe(mut pipe: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut chunk = [0u8; PIPE_CHUNK_BYTES];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_CONTROL_OUTPUT_BYTES.saturating_sub(out.len());
                    if room > 0 {
                        out.extend_from_slice(&chunk[..n.min(room)]);
                    }
                }
            }
        }
        out
    })
}

/// Runs `cmd` with stdin closed and kills + reaps it if it runs past `timeout`.
/// Drains `stdout` and `stderr` concurrently so subprocesses producing >64 KiB
/// never deadlock on full OS pipe buffers.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn run_bounded(cmd: &mut std::process::Command, timeout: Duration) -> std::io::Result<std::process::Output> {
    let mut child = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
    let out_reader = child.stdout.take().map(drain_pipe);
    let err_reader = child.stderr.take().map(drain_pipe);
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            let stdout = out_reader.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
            let stderr = err_reader.map(|h| h.join().unwrap_or_default()).unwrap_or_default();
            return Ok(std::process::Output { status, stdout, stderr });
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("timed out after {}s", timeout.as_secs())));
        }
        std::thread::sleep(SUBPROCESS_POLL_MS);
    }
}

/// A program's picture of the screen, as a PNG file it wrote.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn grab_with(commands: &[Vec<String>], out: &std::path::Path) -> Result<Picture> {
    let mut why = String::from("this computer has no program that takes a picture of the screen");
    for c in commands {
        let Some((program, args)) = c.split_first() else { continue };
        let mut cmd = std::process::Command::new(program);
        cmd.args(args);
        match run_bounded(&mut cmd, CONTROL_TIMEOUT_SECS) {
            Ok(o) if o.status.success() => return Picture::from_png(&std::fs::read(out).context("the picture was not written")?),
            Ok(o) => why = format!("{program}: {}", String::from_utf8_lossy(&o.stderr).trim()),
            Err(e) => why = format!("{program}: {e}"),
        }
    }
    bail!("the screen could not be read: {why}")
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
