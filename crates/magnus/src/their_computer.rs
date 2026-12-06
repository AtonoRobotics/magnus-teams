//! The person's own computer as the server judges it: the folders it
//! granted, read by its own system's rules; the one gate for its tools and
//! for the tools of programs on it; what one answer from it may carry; and
//! the tools the model is offered for it.
//!
//! The server's check of a path is lexical. The machine makes the check that
//! matters, because only it can see its symlinks (`crates/local`).
use crate::boundary::{Action, Facts};
use crate::config::Person;
use crate::desktop::{executes_code, pick, program_of_app};
use crate::kernel::Kernel;
use crate::local::{chosen, in_force, online, Mode};
use crate::policy::Outcome;
use crate::tools::{obj, Audience, Builtin, Label, Risk};
use magnus_adapter_proto::ToolSpec;
use magnus_local_proto::{cut, split, MAX_IMAGE_B64_BYTES};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Set on the ask the organisation's policy makes before an action on the
/// person's computer or in a program on it: by default, before anything
/// irreversible, code included. The kernel's ask, not the person's own, so
/// Allow always is offered. The value is kept in the log as it was first
/// written, for programs.
pub const POLICY_ASK: &str = "kernel:local_program";
/// What the computer reads back may be anyone's words, and is the person's.
const BOTH: Label = Label { untrusted: true, private: true };
/// Said of an irreversible tool, which policy asks about by default.
const ASKED: &str = " The person is asked unless a rule allows it.";

pub const BUILTINS: &[Builtin] = &[
    Builtin { name: "local_read_file", app: "local", risk: Risk::Read, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_write_file", app: "local", risk: Risk::ReversibleWrite, label: Label::PRINCIPAL, audience: Audience::Private },
    Builtin { name: "local_edit_file", app: "local", risk: Risk::Irreversible, label: Label::PRINCIPAL, audience: Audience::Private },
    Builtin { name: "local_delete", app: "local", risk: Risk::Irreversible, label: Label::PRINCIPAL, audience: Audience::Private },
    Builtin { name: "local_exec", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_capture", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_click", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_type", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_key", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
    Builtin { name: "local_scroll", app: "local", risk: Risk::Irreversible, label: BOTH, audience: Audience::Private },
];

/// The system a computer runs, which sets how its paths are written. An
/// agent that names none runs a Unix, as every agent before Windows did.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    #[default]
    Unix,
    Windows,
}

impl Os {
    /// The system an agent names, as Rust's `std::env::consts::OS` says it.
    pub fn named(os: Option<&str>) -> Os {
        if os == Some("windows") {
            Os::Windows
        } else {
            Os::Unix
        }
    }

    /// Whether `path` is absolute and never climbs (`..`).
    pub fn plain_absolute(self, path: &str) -> bool {
        self.parts(path).is_some()
    }

    /// Whether `path` is under one of `folders`, written plainly.
    pub fn within(self, folders: &[String], path: &str) -> bool {
        let Some(p) = self.parts(path) else { return false };
        folders.iter().filter_map(|f| self.parts(f)).any(|f| p.starts_with(&f))
    }

    /// A folder as the person would write it: Windows' `\\?\C:\x` is `C:\x`.
    pub fn shown(self, folder: &str) -> String {
        match self {
            Os::Unix => folder.to_string(),
            Os::Windows => unverbatim(folder),
        }
    }

    /// A plain absolute path's parts, as this system compares them; `None`
    /// for one that is relative or climbs.
    fn parts(self, path: &str) -> Option<Vec<String>> {
        match self {
            Os::Unix => plain(path.strip_prefix('/')?.split('/')),
            Os::Windows => {
                let p = unverbatim(&path.replace('/', "\\"));
                let (root, rest) = match p.strip_prefix(r"\\") {
                    Some(unc) => {
                        let mut it = unc.splitn(3, '\\');
                        let (server, share) = (it.next().filter(|s| !s.is_empty())?, it.next().filter(|s| !s.is_empty())?);
                        (format!(r"\\{server}\{share}"), it.next().unwrap_or_default())
                    }
                    None => {
                        let b = p.as_bytes();
                        if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
                            return None;
                        }
                        (p[..2].to_string(), &p[3..])
                    }
                };
                let mut v = vec![root];
                v.extend(plain(rest.split('\\'))?);
                // Windows does not tell `Documents` from `documents`.
                Some(v.into_iter().map(|s| s.to_lowercase()).collect())
            }
        }
    }
}

/// Windows' verbatim form, which `canonicalize` gives, written plainly:
/// `\\?\C:\x` is `C:\x` and `\\?\UNC\server\share` is `\\server\share`.
fn unverbatim(path: &str) -> String {
    if let Some(unc) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}

/// A path's names, without empty ones and `.`; `None` if one is `..`.
fn plain<'a>(names: impl Iterator<Item = &'a str>) -> Option<Vec<String>> {
    let mut v = vec![];
    for n in names {
        match n {
            "" | "." => {}
            ".." => return None,
            n => v.push(n.to_string()),
        }
    }
    Some(v)
}

/// `None` for no objection, an error to refuse, or a reason to ask a person
/// with the rule that asks.
pub(crate) type Gate = Option<std::result::Result<(String, Option<String>), String>>;

impl Kernel {
    /// The one gate for the person's own computer and for the programs on
    /// it. It refuses what cannot run (no computer, not online, a path
    /// outside the folders, set to never) and asks where the person's
    /// setting asks first, or where the organisation's policy asks: the
    /// boundary hands Auto Review every other policy ask, but on the
    /// person's own computer the policy's ask is the person's to answer.
    pub(crate) fn their_computer_gate(&self, a: &Action, f: &Facts, person: &Person, policy: &Outcome) -> Gate {
        if f.connector.is_some() {
            return None;
        }
        if let Some(p) = program_of_app(&f.app) {
            let device = match pick(&self.desktop_views(&person.id), p.id, a.input["computer"].as_str()) {
                Ok(d) => d,
                Err(why) => return Some(Err(why)),
            };
            let name = self.read(|s| s.local.desktop.get(&device).map(|d| d.name.clone())).unwrap_or_default();
            return ask_of(policy, f, &name);
        }
        if f.app != "local" {
            return None;
        }
        let computer = match chosen(&self.read(|s| s.local.of(&person.id)), &a.input) {
            Ok(c) => c,
            Err(why) => return Some(Err(why)),
        };
        if !online(&computer.id) {
            return Some(Err(format!("{} is not online, so nothing can run on it now", computer.name)));
        }
        if touched(a).is_some_and(|p| !computer.os.within(&computer.folders, p)) {
            let granted: Vec<String> = computer.folders.iter().map(|f| computer.os.shown(f)).collect();
            return Some(Err(format!("that path is outside the folders {} granted: {}", computer.name, granted.join(", "))));
        }
        match in_force(computer.mode, self.local_ceiling(&person.id)) {
            Mode::Never => Some(Err(format!("{} is set to never", computer.name))),
            // The person's own setting: ask first, case 4 of the four asks.
            Mode::Ask => Some(Ok((format!("{} asks before every action", computer.name), Some(crate::asks::LOCAL_ASK_FIRST.to_string())))),
            Mode::Allow => ask_of(policy, f, &computer.name),
        }
    }
}

/// Whether `app` is the person's own computer or a program on it.
pub(crate) fn computer_app(app: &str) -> bool {
    app == "local" || program_of_app(app).is_some()
}

/// The folder an action touches, when it names one.
fn touched(a: &Action) -> Option<&str> {
    a.input["path"].as_str().or_else(|| a.input["cwd"].as_str())
}

/// What the policy's decision means for an action on the computer called
/// `on`: its ask asks the person.
pub(crate) fn ask_of(policy: &Outcome, f: &Facts, on: &str) -> Gate {
    match policy {
        Outcome::Allow { .. } => None,
        Outcome::Deny { reason, .. } => Some(Err(reason.clone())),
        Outcome::Ask { .. } => Some(Ok((asked_before(f, on), Some(POLICY_ASK.to_string())))),
    }
}

fn asked_before(f: &Facts, on: &str) -> String {
    match program_of_app(&f.app) {
        Some(p) if executes_code(p, &f.remote) => format!("{} runs code inside {} on {on}", f.remote, p.title),
        Some(p) => format!("policy asks before {} in {} on {on}", f.remote, p.title),
        None => format!("policy asks before {} on {on}", doing(&f.name)),
    }
}

/// What one of the computer's tools does, as an ask names it.
fn doing(tool: &str) -> &'static str {
    match tool {
        "local_read_file" => "reading a file",
        "local_write_file" => "writing a new file",
        "local_edit_file" => "replacing a file",
        "local_delete" => "deleting",
        "local_exec" => "running a command",
        "local_capture" => "using the screen, camera or microphone",
        "local_click" => "clicking",
        "local_type" => "typing",
        "local_key" => "pressing keys",
        "local_scroll" => "scrolling",
        _ => "acting",
    }
}

/// The tools whose answer ends with a picture of the screen or the camera.
fn looks(tool: &str) -> bool {
    matches!(tool, "local_capture" | "local_click" | "local_type" | "local_key" | "local_scroll")
}

/// What the model gets of the machine's answer to `tool`: its words within
/// the wire's limit, saying where they were cut, and its picture whole or
/// left out, saying so. A picture is never cut: a cut one is not an image.
pub(crate) fn answer(tool: &str, ok: bool, text: &str) -> (String, bool, Option<Value>) {
    let (words, image) = if ok && looks(tool) { split(text) } else { (text, None) };
    let Some(image) = image else { return (cut(text), !ok, None) };
    let words = cut(words.trim());
    if image.len() > MAX_IMAGE_B64_BYTES {
        let left_out = format!("The picture was left out: its {} bytes of base64 are over the {MAX_IMAGE_B64_BYTES} one answer may carry.", image.len());
        return (if words.is_empty() { left_out } else { format!("{words}\n{left_out}") }, false, None);
    }
    let words = if words.is_empty() { "The capture is attached.".to_string() } else { words };
    (words, false, Some(json!({ "image_b64": image })))
}

/// What a path is, with the folders each of `computers` granted, so the
/// model knows them before its first call.
fn path_described(computers: &[crate::local::Computer]) -> String {
    let granted: Vec<String> =
        computers.iter().filter(|c| !c.removed).map(|c| format!("{}: {}", c.name, c.folders.iter().map(|f| c.os.shown(f)).collect::<Vec<_>>().join(", "))).collect();
    if granted.is_empty() {
        return "an absolute path inside a granted folder".into();
    }
    format!("an absolute path inside a granted folder. The folders granted, by computer: {}", granted.join("; "))
}

/// The tools of the person's own computer, offered once one is connected,
/// with the folders `computers` granted. An irreversible one says that the
/// person is asked.
pub(crate) fn specs(computers: &[crate::local::Computer]) -> Vec<ToolSpec> {
    let tool = |name: &str, description: &str, props: Value, needs: &[&str]| {
        let asks = BUILTINS.iter().any(|b| b.name == name && b.risk == Risk::Irreversible);
        ToolSpec { name: name.into(), description: format!("{description}{}", if asks { ASKED } else { "" }), input_schema: obj(props, needs) }
    };
    let path = json!({ "type": "string", "description": path_described(computers) });
    let text = json!({ "type": "string" });
    let on = json!({ "type": "string", "description": "which computer, when there is more than one" });
    let xy = json!({ "type": "integer", "description": "pixels in the last picture of the screen" });
    vec![
        tool("local_read_file", "Read a file on the person's own computer, inside a folder they granted.", json!({ "path": path, "computer": on }), &["path"]),
        tool(
            "local_write_file",
            "Create a new file on the person's own computer. It never overwrites.",
            json!({ "path": path, "content": text, "computer": on }),
            &["path", "content"],
        ),
        tool("local_edit_file", "Replace a file on the person's own computer.", json!({ "path": path, "content": text, "computer": on }), &["path", "content"]),
        tool("local_delete", "Delete a file or empty folder on the person's own computer.", json!({ "path": path, "computer": on }), &["path"]),
        tool(
            "local_exec",
            "Run a command on the person's own computer. It sees the granted folders and has no network unless you set network, which installs need.",
            json!({ "command": text, "cwd": path, "computer": on, "network": { "type": "boolean" } }),
            &["command"],
        ),
        tool(
            "local_capture",
            "See the screen or the camera, or record the microphone to a granted folder. The computer asks its owner for access the first time.",
            json!({ "kind": { "type": "string", "enum": ["screen", "camera", "microphone"] }, "seconds": { "type": "integer" }, "computer": on }),
            &["kind"],
        ),
        tool(
            "local_click",
            "Click at a point in the last picture of the screen. Answers with the screen after.",
            json!({ "x": xy, "y": xy, "button": { "type": "string", "enum": ["left", "right", "middle"] }, "double": { "type": "boolean" }, "computer": on }),
            &["x", "y"],
        ),
        tool("local_type", "Type text into whatever has the keyboard. Answers with the screen after.", json!({ "text": text, "computer": on }), &["text"]),
        tool("local_key", "Press keys, as ctrl+s, Return or alt+Tab; several apart by spaces. Answers with the screen after.", json!({ "keys": text, "computer": on }), &["keys"]),
        tool(
            "local_scroll",
            "Scroll at a point in the last picture of the screen, down by notches (negative for up). Answers with the screen after.",
            json!({ "x": xy, "y": xy, "down": { "type": "integer" }, "computer": on }),
            &["x", "y", "down"],
        ),
    ]
}

#[cfg(test)]
#[path = "their_computer_tests.rs"]
mod tests;
