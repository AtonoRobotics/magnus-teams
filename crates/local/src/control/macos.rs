//! macOS's screen, mouse and keyboard: a picture from `screencapture`, and
//! input through a JavaScript for Automation script. What the script acts
//! on reaches it as JSON in its environment, never as script text, so no
//! typed text can become code. macOS asks the person to allow screen
//! recording and accessibility the first time.
use super::keys::{Chord, Key, Modifier, Named};
use super::picture::Picture;
use super::{Act, Button};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::process::Command;

const OSASCRIPT: &str = "/usr/bin/osascript";
const SCREENCAPTURE: &str = "/usr/sbin/screencapture";
const ARGS_ENV: &str = "MAGNUS_CONTROL_JSON";

/// Shares of the main screen become its points; System Events presses keys.
const SCRIPT: &str = r#"
ObjC.import('CoreGraphics'); ObjC.import('AppKit');
const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_CONTROL_JSON')));
const frame = $.NSScreen.screens.objectAtIndex(0).frame;
const at = () => $.CGPointMake(a.x * frame.size.width, a.y * frame.size.height);
const post = (type, p, b) => $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateMouseEvent(null, type, p, b));
if (a.op === 'click') {
  const p = at();
  const [down, up, b] = a.button === 'right' ? [$.kCGEventRightMouseDown, $.kCGEventRightMouseUp, $.kCGMouseButtonRight]
    : a.button === 'middle' ? [$.kCGEventOtherMouseDown, $.kCGEventOtherMouseUp, $.kCGMouseButtonCenter]
    : [$.kCGEventLeftMouseDown, $.kCGEventLeftMouseUp, $.kCGMouseButtonLeft];
  post($.kCGEventMouseMoved, p, b);
  for (let i = 0; i < (a.double ? 2 : 1); i++) { post(down, p, b); post(up, p, b); }
} else if (a.op === 'scroll') {
  post($.kCGEventMouseMoved, at(), $.kCGMouseButtonLeft);
  $.CGEventPost($.kCGHIDEventTap, $.CGEventCreateScrollWheelEvent2(null, $.kCGScrollEventUnitLine, 1, -3 * a.down, 0, 0));
} else {
  const se = Application('System Events');
  if (a.op === 'type') se.keystroke(a.text);
  for (const k of a.keys || []) {
    const using = k.mods.map(m => m + ' down');
    if (k.code !== null) se.keyCode(k.code, { using }); else se.keystroke(k.char, { using });
  }
}
"#;

pub(crate) fn grab() -> Result<Picture> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("screen.png");
    let o = out.display().to_string();
    super::grab_with(&[vec![SCREENCAPTURE.to_string(), "-x".into(), "-m".into(), "-t".into(), "png".into(), o]], &out)
}

/// The key code of a named key, or the character a letter or sign types.
fn key(k: Key) -> (Value, Value) {
    let code = |c: u16| (json!(c), Value::Null);
    match k {
        Key::Named(n) => match n {
            Named::Enter => code(36),
            Named::Tab => code(48),
            Named::Space => code(49),
            Named::Backspace => code(51),
            Named::Escape => code(53),
            Named::Delete => code(117),
            Named::Left => code(123),
            Named::Right => code(124),
            Named::Down => code(125),
            Named::Up => code(126),
            Named::Home => code(115),
            Named::End => code(119),
            Named::PageUp => code(116),
            Named::PageDown => code(121),
            Named::Insert => code(114),
            Named::F(n) => code(match n {
                1 => 122,
                2 => 120,
                3 => 99,
                4 => 118,
                5 => 96,
                6 => 97,
                7 => 98,
                8 => 100,
                9 => 101,
                10 => 109,
                11 => 103,
                12 => 111,
                13 => 105,
                14 => 107,
                15 => 113,
                16 => 106,
                17 => 64,
                18 => 79,
                19 => 80,
                _ => 90,
            }),
        },
        Key::Char(c) => (Value::Null, json!(c.to_string())),
    }
}

fn chord(c: &Chord) -> Value {
    let mods: Vec<&str> = c
        .mods
        .iter()
        .map(|m| match m {
            Modifier::Ctrl => "control",
            Modifier::Shift => "shift",
            Modifier::Alt => "option",
            Modifier::Super => "command",
        })
        .collect();
    let (code, char) = key(c.key);
    json!({ "mods": mods, "code": code, "char": char })
}

pub(crate) fn perform(act: &Act) -> Result<()> {
    let args = match act {
        Act::Click { at, button, double } => {
            let b = match button {
                Button::Left => "left",
                Button::Right => "right",
                Button::Middle => "middle",
            };
            json!({ "op": "click", "x": at.0, "y": at.1, "button": b, "double": double })
        }
        Act::Type(text) => json!({ "op": "type", "text": text }),
        Act::Keys(chords) => json!({ "op": "key", "keys": chords.iter().map(chord).collect::<Vec<_>>() }),
        Act::Scroll { at, down } => json!({ "op": "scroll", "x": at.0, "y": at.1, "down": down }),
    };
    let mut cmd = Command::new(OSASCRIPT);
    cmd.args(["-l", "JavaScript", "-e", SCRIPT]).env(ARGS_ENV, args.to_string());
    let out = super::run_bounded(&mut cmd, super::CONTROL_TIMEOUT_SECS).context("osascript did not finish")?;
    if !out.status.success() {
        bail!("macOS refused: {}. Allow Magnus under System Settings, Privacy & Security, Accessibility.", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}
