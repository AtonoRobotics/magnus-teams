//! Windows' screen, mouse and keyboard, through the system's own calls: the
//! main screen copied from its device context, and input sent as if from
//! the person's own mouse and keyboard. The process is made aware of the
//! screen's scaling first, so the picture has the screen's real pixels.
use super::keys::{Chord, Key, Modifier, Named};
use super::picture::Picture;
use super::{Act, Button};
use anyhow::{bail, Result};
use std::ffi::c_void;
use std::sync::Once;
use std::time::Duration;

type Handle = isize;

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    mouse_data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeybdInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union InputUnion {
    mi: MouseInput,
    ki: KeybdInput,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    kind: u32,
    u: InputUnion,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_ppm: i32,
    y_ppm: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct LastInputInfo {
    size: u32,
    time: u32,
}

#[link(name = "user32")]
extern "system" {
    fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
    fn GetDC(window: Handle) -> Handle;
    fn ReleaseDC(window: Handle, dc: Handle) -> i32;
    fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, width: i32, height: i32) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn BitBlt(dest: Handle, x: i32, y: i32, width: i32, height: i32, src: Handle, sx: i32, sy: i32, rop: u32) -> i32;
    fn GetDIBits(dc: Handle, bitmap: Handle, start: u32, lines: u32, bits: *mut c_void, info: *mut BitmapInfo, usage: u32) -> i32;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetTickCount() -> u32;
}

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const MOUSEEVENTF_MOVE: u32 = 0x0001;
const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;
const WHEEL_DELTA: i32 = 120;
/// Absolute mouse positions run from 0 to this across the main screen.
const ABSOLUTE_SPAN: f64 = 65535.0;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const SRCCOPY: u32 = 0x00CC_0020;
const CAPTUREBLT: u32 = 0x4000_0000;
const DIB_RGB_COLORS: u32 = 0;
/// DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2.
const PER_MONITOR_AWARE_V2: Handle = -4;
const VK_RETURN: u16 = 0x0D;
const VK_TAB: u16 = 0x09;

static AWARE: Once = Once::new();

/// The screen's real pixels, not the scaled ones an unaware program is shown.
fn aware() {
    // SAFETY: a documented call with a documented constant; failure leaves the default.
    AWARE.call_once(|| unsafe {
        SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
    });
}

/// How long since the person last touched the mouse or keyboard.
pub(crate) fn idle() -> Option<Duration> {
    let mut info = LastInputInfo { size: std::mem::size_of::<LastInputInfo>() as u32, time: 0 };
    // SAFETY: `info` is a LASTINPUTINFO with its size set, as the call requires.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: no arguments.
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(u64::from(now.wrapping_sub(info.time))))
}

/// The main screen's pixels.
pub(crate) fn grab() -> Result<Picture> {
    aware();
    // SAFETY: each handle is checked, used on this thread, and released below.
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        if w <= 0 || h <= 0 {
            bail!("Windows gave no size for the screen");
        }
        let screen = GetDC(0);
        if screen == 0 {
            bail!("Windows gave no access to the screen");
        }
        let mem = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let mut ok = mem != 0 && bitmap != 0;
        if ok {
            let old = SelectObject(mem, bitmap);
            ok = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY | CAPTUREBLT) != 0;
            SelectObject(mem, old);
        }
        if ok {
            let header =
                BitmapInfoHeader { size: 40, width: w, height: -h, planes: 1, bit_count: 32, compression: 0, size_image: 0, x_ppm: 0, y_ppm: 0, clr_used: 0, clr_important: 0 };
            let mut info = BitmapInfo { header, colors: [0] };
            ok = GetDIBits(mem, bitmap, 0, h as u32, bgra.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) == h;
        }
        if bitmap != 0 {
            DeleteObject(bitmap);
        }
        if mem != 0 {
            DeleteDC(mem);
        }
        ReleaseDC(0, screen);
        if !ok {
            bail!("Windows would not copy the screen");
        }
        Ok(Picture::from_bgra(w as u32, h as u32, &bgra))
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: u32) -> Input {
    Input { kind: INPUT_MOUSE, u: InputUnion { mi: MouseInput { dx, dy, mouse_data: data as u32, flags, time: 0, extra: 0 } } }
}

fn keyboard(vk: u16, scan: u16, flags: u32) -> Input {
    Input { kind: INPUT_KEYBOARD, u: InputUnion { ki: KeybdInput { vk, scan, flags, time: 0, extra: 0 } } }
}

fn send(inputs: &[Input]) -> Result<()> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: a slice of INPUT structures, its length and the structure's size.
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<Input>() as i32) };
    if sent as usize != inputs.len() {
        bail!("Windows took {sent} of {} inputs: another program may be blocking input, such as one run as administrator", inputs.len());
    }
    Ok(())
}

fn to(at: (f64, f64)) -> Input {
    let (x, y) = ((at.0 * ABSOLUTE_SPAN).round() as i32, (at.1 * ABSOLUTE_SPAN).round() as i32);
    mouse(x, y, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE)
}

fn modifier_key(m: Modifier) -> u16 {
    match m {
        Modifier::Ctrl => 0x11,
        Modifier::Shift => 0x10,
        Modifier::Alt => 0x12,
        Modifier::Super => 0x5B,
    }
}

/// The virtual key, and whether it is one of the extended keys.
fn virtual_key(k: Key) -> Result<(u16, bool)> {
    Ok(match k {
        Key::Named(n) => match n {
            Named::Enter => (VK_RETURN, false),
            Named::Tab => (VK_TAB, false),
            Named::Escape => (0x1B, false),
            Named::Backspace => (0x08, false),
            Named::Delete => (0x2E, true),
            Named::Space => (0x20, false),
            Named::Up => (0x26, true),
            Named::Down => (0x28, true),
            Named::Left => (0x25, true),
            Named::Right => (0x27, true),
            Named::Home => (0x24, true),
            Named::End => (0x23, true),
            Named::PageUp => (0x21, true),
            Named::PageDown => (0x22, true),
            Named::Insert => (0x2D, true),
            Named::F(n) => (0x6F + u16::from(n), false),
        },
        Key::Char(c) if c.is_ascii_alphanumeric() => (c.to_ascii_uppercase() as u16, false),
        Key::Char(c) => match c {
            ';' => (0xBA, false),
            '=' => (0xBB, false),
            ',' => (0xBC, false),
            '-' => (0xBD, false),
            '.' => (0xBE, false),
            '/' => (0xBF, false),
            '`' => (0xC0, false),
            '[' => (0xDB, false),
            '\\' => (0xDC, false),
            ']' => (0xDD, false),
            '\'' => (0xDE, false),
            other => bail!("{other} is not a key on its own; type it instead"),
        },
    })
}

fn chord(c: &Chord) -> Result<Vec<Input>> {
    let (vk, extended) = virtual_key(c.key)?;
    let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let mut v: Vec<Input> = c.mods.iter().map(|m| keyboard(modifier_key(*m), 0, 0)).collect();
    v.push(keyboard(vk, 0, ext));
    v.push(keyboard(vk, 0, ext | KEYEVENTF_KEYUP));
    v.extend(c.mods.iter().rev().map(|m| keyboard(modifier_key(*m), 0, KEYEVENTF_KEYUP)));
    Ok(v)
}

fn typed(text: &str) -> Vec<Input> {
    let mut v = vec![];
    for ch in text.chars() {
        match ch {
            '\r' => {}
            '\n' => v.extend([keyboard(VK_RETURN, 0, 0), keyboard(VK_RETURN, 0, KEYEVENTF_KEYUP)]),
            '\t' => v.extend([keyboard(VK_TAB, 0, 0), keyboard(VK_TAB, 0, KEYEVENTF_KEYUP)]),
            _ => {
                let mut units = [0u16; 2];
                for u in ch.encode_utf16(&mut units) {
                    v.extend([keyboard(0, *u, KEYEVENTF_UNICODE), keyboard(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
                }
            }
        }
    }
    v
}

pub(crate) fn perform(act: &Act) -> Result<()> {
    aware();
    match act {
        Act::Click { at, button, double } => {
            let (down, up) = match button {
                Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            };
            let mut v = vec![to(*at)];
            for _ in 0..if *double { 2 } else { 1 } {
                v.extend([mouse(0, 0, 0, down), mouse(0, 0, 0, up)]);
            }
            send(&v)
        }
        Act::Type(text) => send(&typed(text)),
        Act::Keys(chords) => {
            for c in chords {
                send(&chord(c)?)?;
            }
            Ok(())
        }
        Act::Scroll { at, down } => send(&[to(*at), mouse(0, 0, -(*down as i32) * WHEEL_DELTA, MOUSEEVENTF_WHEEL)]),
    }
}
