//! Linux's screen, mouse and keyboard: a picture from grim, GNOME's
//! screenshot or ImageMagick, and input through xdotool, or ydotool where
//! there is no X server for xdotool to reach.
use super::keys::{Chord, Key, Modifier, Named};
use super::picture::Picture;
use super::{Act, Button};
use anyhow::{bail, Context, Result};
use std::process::Command;

pub(crate) fn grab() -> Result<Picture> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("screen.png");
    let o = out.display().to_string();
    let commands: Vec<Vec<String>> =
        [vec!["grim", &o], vec!["gnome-screenshot", "-f", &o], vec!["import", "-window", "root", &o]].iter().map(|c| c.iter().map(|s| s.to_string()).collect()).collect();
    super::grab_with(&commands, &out)
}

fn pixel(share: f64, size: u32) -> String {
    ((share * f64::from(size)) as u32).min(size.saturating_sub(1)).to_string()
}

fn key_name(k: Key) -> Result<String> {
    Ok(match k {
        Key::Named(n) => match n {
            Named::Enter => "Return".into(),
            Named::Tab => "Tab".into(),
            Named::Escape => "Escape".into(),
            Named::Backspace => "BackSpace".into(),
            Named::Delete => "Delete".into(),
            Named::Space => "space".into(),
            Named::Up => "Up".into(),
            Named::Down => "Down".into(),
            Named::Left => "Left".into(),
            Named::Right => "Right".into(),
            Named::Home => "Home".into(),
            Named::End => "End".into(),
            Named::PageUp => "Prior".into(),
            Named::PageDown => "Next".into(),
            Named::Insert => "Insert".into(),
            Named::F(n) => format!("F{n}"),
        },
        Key::Char(c) if c.is_ascii_alphanumeric() => c.to_string(),
        Key::Char(c) => match c {
            ';' => "semicolon",
            '=' => "equal",
            ',' => "comma",
            '-' => "minus",
            '.' => "period",
            '/' => "slash",
            '`' => "grave",
            '[' => "bracketleft",
            '\\' => "backslash",
            ']' => "bracketright",
            '\'' => "apostrophe",
            other => bail!("{other} is not a key on its own; type it instead"),
        }
        .into(),
    })
}

fn chord_name(c: &Chord) -> Result<String> {
    let mut words: Vec<String> = c
        .mods
        .iter()
        .map(|m| {
            match m {
                Modifier::Ctrl => "ctrl",
                Modifier::Shift => "shift",
                Modifier::Alt => "alt",
                Modifier::Super => "super",
            }
            .to_string()
        })
        .collect();
    words.push(key_name(c.key)?);
    Ok(words.join("+"))
}

/// The xdotool commands for an action on a screen of `screen` pixels.
pub(crate) fn xdotool(act: &Act, screen: (u32, u32)) -> Result<Vec<Vec<String>>> {
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<String>>();
    Ok(match act {
        Act::Click { at, button, double } => {
            let b = match button {
                Button::Left => "1",
                Button::Middle => "2",
                Button::Right => "3",
            };
            let mut c = s(&["mousemove", &pixel(at.0, screen.0), &pixel(at.1, screen.1), "click"]);
            if *double {
                c.extend(s(&["--repeat", "2"]));
            }
            c.push(b.into());
            vec![c]
        }
        Act::Type(text) => vec![s(&["type", "--delay", "20", "--", text])],
        Act::Keys(chords) => {
            let mut c = s(&["key", "--"]);
            for k in chords {
                c.push(chord_name(k)?);
            }
            vec![c]
        }
        Act::Scroll { at, down } => {
            let b = if *down >= 0 { "5" } else { "4" };
            vec![s(&["mousemove", &pixel(at.0, screen.0), &pixel(at.1, screen.1), "click", "--repeat", &down.unsigned_abs().max(1).to_string(), b])]
        }
    })
}

/// The ydotool commands for an action, where it has one.
pub(crate) fn ydotool(act: &Act, screen: (u32, u32)) -> Result<Vec<Vec<String>>> {
    let s = |v: &[&str]| v.iter().map(|w| w.to_string()).collect::<Vec<String>>();
    Ok(match act {
        Act::Click { at, button, double } => {
            let code = match button {
                Button::Left => "0xC0",
                Button::Right => "0xC1",
                Button::Middle => "0xC2",
            };
            let mut click = s(&["click"]);
            if *double {
                click.extend(s(&["--repeat", "2"]));
            }
            click.push(code.into());
            vec![s(&["mousemove", "--absolute", "-x", &pixel(at.0, screen.0), "-y", &pixel(at.1, screen.1)]), click]
        }
        Act::Type(text) => vec![s(&["type", "--", text])],
        Act::Keys(_) | Act::Scroll { .. } => bail!("keys and scrolling need xdotool, which this computer does not have"),
    })
}

fn run(program: &str, commands: &[Vec<String>]) -> std::io::Result<Result<()>> {
    for c in commands {
        let mut cmd = Command::new(program);
        cmd.args(c);
        let out = super::run_bounded(&mut cmd, super::CONTROL_TIMEOUT_SECS)?;
        if !out.status.success() {
            return Ok(Err(anyhow::anyhow!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim())));
        }
    }
    Ok(Ok(()))
}

pub(crate) fn perform(act: &Act, screen: (u32, u32)) -> Result<()> {
    if std::env::var_os("DISPLAY").is_some() {
        match run("xdotool", &xdotool(act, screen)?) {
            Ok(done) => return done,
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e).context("xdotool did not start"),
            Err(_) => {}
        }
    }
    match run("ydotool", &ydotool(act, screen)?) {
        Ok(done) => done,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!("using the mouse and keyboard here needs xdotool (or ydotool on Wayland), which this computer does not have"),
        Err(e) => Err(e).context("ydotool did not start"),
    }
}
