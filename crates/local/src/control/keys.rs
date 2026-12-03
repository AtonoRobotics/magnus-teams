//! Keys as the agent names them, `ctrl+s` or `Return` as on its own
//! computer, read once into keys every system can press.
use anyhow::{bail, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Modifier {
    Ctrl,
    Shift,
    Alt,
    /// The Windows key, Command on a Mac, Super on Linux.
    Super,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Named {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    /// F1 to F24.
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Named(Named),
    /// A letter, digit or sign, as typed without shift.
    Char(char),
}

/// Keys held, and the one pressed while they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chord {
    pub mods: Vec<Modifier>,
    pub key: Key,
}

/// The most chords one key action presses.
const MAX_CHORDS: usize = 16;

fn modifier(word: &str) -> Option<Modifier> {
    Some(match word {
        "ctrl" | "control" => Modifier::Ctrl,
        "shift" => Modifier::Shift,
        "alt" | "option" => Modifier::Alt,
        "super" | "win" | "windows" | "meta" | "cmd" | "command" => Modifier::Super,
        _ => return None,
    })
}

fn key(word: &str) -> Option<Key> {
    let named = match word {
        "enter" | "return" | "kp_enter" => Named::Enter,
        "tab" => Named::Tab,
        "escape" | "esc" => Named::Escape,
        "backspace" => Named::Backspace,
        "delete" | "del" => Named::Delete,
        "space" => Named::Space,
        "up" => Named::Up,
        "down" => Named::Down,
        "left" => Named::Left,
        "right" => Named::Right,
        "home" => Named::Home,
        "end" => Named::End,
        "pageup" | "page_up" | "prior" => Named::PageUp,
        "pagedown" | "page_down" | "next" => Named::PageDown,
        "insert" => Named::Insert,
        _ => {
            if let Some(n) = word.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n)) {
                return Some(Key::Named(Named::F(n)));
            }
            let mut chars = word.chars();
            return match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_graphic() => Some(Key::Char(c)),
                _ => None,
            };
        }
    };
    Some(Key::Named(named))
}

/// `keys`: chords apart by spaces, each keys joined by `+`, as `ctrl+a Delete`.
pub(crate) fn parse(keys: &str) -> Result<Vec<Chord>> {
    let mut chords = vec![];
    for chord in keys.split_whitespace() {
        let words: Vec<String> = chord.split('+').map(|w| w.to_ascii_lowercase()).collect();
        let Some((last, held)) = words.split_last() else { continue };
        let mut mods = vec![];
        for w in held {
            match modifier(w) {
                Some(m) if !mods.contains(&m) => mods.push(m),
                Some(_) => {}
                None => bail!("{w} in {chord} is not a key held with another, like ctrl, shift, alt or super"),
            }
        }
        let Some(key) = key(last) else { bail!("{last} is not a key this computer knows, like Return, Tab, a or F5") };
        chords.push(Chord { mods, key });
    }
    if chords.is_empty() {
        bail!("name the keys, like ctrl+s or Return");
    }
    if chords.len() > MAX_CHORDS {
        bail!("one key action presses at most {MAX_CHORDS} keys");
    }
    Ok(chords)
}
