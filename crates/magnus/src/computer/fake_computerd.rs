//! The one fake computerd the computer tests share. It reads each
//! connection's first line as computerd does, into the typed `Request`, so a
//! request computerd would not know comes back "bad request" as it would. It
//! remembers in memory what it was asked and which computers lost their
//! overlay. After a `connect` it is the computer's guest agent too, and reads
//! each line as a `GuestRequest`, answering at once as the real agent would.
//! Its `Script` makes it full, old, down, unable to wake one computer, a
//! guest that cannot confirm a handback clean, or a relay that fails a
//! connection. It keeps which computers it has, runs and has paused.

use magnus_computerd_proto::guest::GuestRequest;
use magnus_computerd_proto::{Request, OPS};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

/// What happens to one guest connection, in the order they come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    /// The relay could not reach the guest: nothing is read past the connect.
    Unreached,
    /// The guest takes the request and answers it.
    Answers,
    /// The guest takes the request and goes away without answering.
    TakesAndCloses,
}

/// How the fake behaves; a test changes it with `Fake::set`.
#[derive(Default)]
pub(super) struct Script {
    /// The server has no room: every wake is refused for capacity.
    pub full: bool,
    /// Built before `version` and `erase_volume`, as the server's was on
    /// 2026-11-11: it refuses both as a bad request.
    pub old: bool,
    /// The guest cannot confirm a takeover left nothing running.
    pub unclean: bool,
    /// What `version` says it serves. None: every request there is.
    pub ops: Option<Vec<String>>,
    /// How the next guest connections go. Once empty, each is answered.
    pub turns: VecDeque<Turn>,
    /// Restarting: every request is refused, as a socket nobody listens on.
    pub down: bool,
    /// Computers whose wake fails for a reason other than room.
    pub broken: HashSet<String>,
}

#[derive(Default)]
struct Memory {
    script: Script,
    /// Every line it read, computerd's and the guests', as sent.
    asked: Vec<Value>,
    connections: usize,
    /// Computers whose overlay was thrown away (a destroy, an erase): as the
    /// real one, they wake on a fresh one.
    fresh: HashSet<String>,
    /// The computers it has: made, and not deleted with their volume.
    held: BTreeSet<String>,
    /// Those whose VM runs, and those whose VM is paused.
    live: HashSet<String>,
    paused: HashSet<String>,
    /// Pooled virtual displays allocated by DisplayAlloc (:10..:25).
    vdisplays: BTreeMap<u16, String>,
}

type Shared = Arc<Mutex<Memory>>;

pub(super) struct Fake {
    pub socket: PathBuf,
    memory: Shared,
    _dir: Option<tempfile::TempDir>,
}

impl Fake {
    /// A fake in a directory of its own.
    pub fn start() -> Fake {
        let dir = tempfile::tempdir().unwrap();
        let mut f = Fake::at(&dir.path().join("computerd.sock"));
        f._dir = Some(dir);
        f
    }

    /// A fake listening at `socket`.
    pub fn at(socket: &Path) -> Fake {
        let listener = UnixListener::bind(socket).unwrap();
        let memory: Shared = Arc::default();
        let m = memory.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = listener.accept().await {
                tokio::spawn(connection(s, m.clone()));
            }
        });
        Fake { socket: socket.to_path_buf(), memory, _dir: None }
    }

    pub fn set(&self, change: impl FnOnce(&mut Script)) {
        change(&mut self.memory.lock().unwrap().script);
    }

    /// Every line it was sent, in order.
    pub fn asked(&self) -> Vec<Value> {
        self.memory.lock().unwrap().asked.clone()
    }

    /// The lines it was sent with this `op`, computerd's or a guest's.
    pub fn asked_op(&self, op: &str) -> Vec<Value> {
        self.asked().into_iter().filter(|r| r["op"] == op).collect()
    }

    /// The computers it has now.
    pub fn held(&self) -> std::collections::BTreeSet<String> {
        self.memory.lock().unwrap().held.clone()
    }

    pub fn connections(&self) -> usize {
        self.memory.lock().unwrap().connections
    }
}

async fn connection(s: UnixStream, memory: Shared) {
    let (r, mut w) = s.into_split();
    let mut lines = BufReader::new(r).lines();
    let Ok(Some(first)) = lines.next_line().await else { return };
    {
        let mut m = memory.lock().unwrap();
        m.connections += 1;
        m.asked.push(serde_json::from_str(&first).unwrap_or(Value::Null));
    }
    let req = serde_json::from_str::<Request>(&first);
    if let Ok(Request::Connect { .. }) = req {
        return guest(lines, w, memory).await;
    }
    let reply = match req {
        Ok(req) => answer(req, &mut memory.lock().unwrap()),
        // computerd's own words: `context("bad request")`, shown with `{:#}`.
        Err(e) => refused(format!("bad request: {e}")),
    };
    let _ = w.write_all(format!("{reply}\n").as_bytes()).await;
}

fn refused(error: String) -> Value {
    json!({ "ok": false, "error": error })
}

fn ok(mut v: Value) -> Value {
    v["ok"] = json!(true);
    v
}

/// What computerd answers. A request this fake does not model is refused.
fn answer(req: Request, m: &mut Memory) -> Value {
    let op = req.op();
    if m.script.down {
        return refused("Connection refused (os error 111)".into());
    }
    match req {
        Request::Version | Request::EraseVolume { .. } if m.script.old => refused(format!("bad request: unknown variant `{op}`")),
        Request::Version => {
            let ops = m.script.ops.clone().unwrap_or_else(|| OPS.iter().map(|o| o.to_string()).collect());
            ok(json!({ "version": "0.0.0", "base_id": null, "ops": ops }))
        }
        Request::Wake { .. } if m.script.full => refused("computerd already runs as many computers as it may".into()),
        Request::Wake { id } if m.script.broken.contains(&id) => refused(format!("no computer {id}")),
        Request::Wake { id } => {
            m.paused.remove(&id);
            m.live.insert(id.clone());
            let new = m.fresh.remove(&id);
            ok(json!({ "resumed": !new, "overlay_fresh": new }))
        }
        Request::Destroy { id, delete_volume } => {
            m.live.remove(&id);
            m.paused.remove(&id);
            if delete_volume {
                m.held.remove(&id);
            }
            m.fresh.insert(id);
            ok(json!({}))
        }
        Request::EraseVolume { id } => {
            m.fresh.insert(id);
            ok(json!({}))
        }
        Request::Create { id } => {
            m.held.insert(id);
            ok(json!({}))
        }
        Request::List => ok(json!({ "computers": m.held.iter().collect::<Vec<_>>() })),
        Request::Pause { id } => {
            m.live.remove(&id);
            m.paused.insert(id);
            ok(json!({}))
        }
        Request::Resume { id } if !m.paused.contains(&id) => refused(format!("computer {id} is not paused")),
        Request::Resume { id } => {
            m.paused.remove(&id);
            m.live.insert(id);
            ok(json!({}))
        }
        Request::Stop { id } | Request::Hibernate { id } => {
            m.live.remove(&id);
            m.paused.remove(&id);
            ok(json!({}))
        }
        Request::StartBrowser { id } => {
            m.live.insert(id);
            ok(json!({}))
        }
        Request::Status { id } => {
            let state = if m.paused.contains(&id) {
                "paused"
            } else if m.live.contains(&id) {
                "running"
            } else {
                "stopped"
            };
            ok(json!({ "state": state }))
        }
        Request::SealVolume { .. } | Request::UnsealVolume { .. } => ok(json!({})),
        Request::Capacity => ok(json!({ "live": 0 })),
        Request::StartHelper { .. } => ok(json!({})),
        _ => refused(format!("the fake computerd does not do {op}")),
    }
}

/// The guest agent, after computerd's relay said it reached it.
async fn guest(mut lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>, mut w: tokio::net::unix::OwnedWriteHalf, memory: Shared) {
    let turn = memory.lock().unwrap().script.turns.pop_front().unwrap_or(Turn::Answers);
    if turn == Turn::Unreached {
        let _ = w.write_all(format!("{}\n", refused("Connection reset by peer (os error 104)".into())).as_bytes()).await;
        return;
    }
    if w.write_all(format!("{}\n", ok(json!({}))).as_bytes()).await.is_err() {
        return;
    }
    while let Ok(Some(line)) = lines.next_line().await {
        let reply = {
            let mut m = memory.lock().unwrap();
            m.asked.push(serde_json::from_str(&line).unwrap_or(Value::Null));
            if turn == Turn::TakesAndCloses {
                return;
            }
            guest_answer(&line, &mut m)
        };
        if w.write_all(format!("{reply}\n").as_bytes()).await.is_err() {
            return;
        }
    }
}

/// As `sandbox/guest` answers, with every desktop action's screenshot "SHOT".
fn guest_answer(line: &str, m: &mut Memory) -> Value {
    let req = match serde_json::from_str::<GuestRequest>(line) {
        Ok(req) => req,
        Err(e) => return json!({ "error": format!("bad request: {e}") }),
    };
    match req {
        GuestRequest::Ping | GuestRequest::Sync | GuestRequest::ZeroFree | GuestRequest::Erase { .. } | GuestRequest::TakeoverBegin => json!({ "ok": true }),
        GuestRequest::Reset { .. } | GuestRequest::Freeze | GuestRequest::Thaw => json!({ "ok": true }),
        GuestRequest::Exec { .. } => json!({ "exit_code": 0 }),
        GuestRequest::Read { path, .. } => json!({ "data_b64": "SHOT", "path": path }),
        GuestRequest::Write { path, .. } => json!({ "ok": true, "path": path }),
        GuestRequest::List { path } => json!({ "path": path, "entries": [] }),
        GuestRequest::TakeoverLeftovers => json!({ "ok": true, "programs": ["gedit"] }),
        GuestRequest::TakeoverEnd if m.script.unclean => json!({ "error": "1 processes started during the takeover would not stop: spy (pid 9)" }),
        GuestRequest::TakeoverEnd => json!({ "ok": true, "stopped": ["spy (pid 9)"], "stopped_count": 1, "removed": [] }),
        GuestRequest::DisplayAlloc { run_id } => {
            if let Some((&slot, _)) = m.vdisplays.iter().find(|(_, rid)| *rid == &run_id) {
                return json!({
                    "ok": true,
                    "display": format!(":{slot}"),
                    "display_num": slot,
                    "cdp_port": 9222 + slot,
                    "run_id": run_id,
                    "reused": true,
                });
            }
            if let Some(slot) = (10u16..=25).find(|n| !m.vdisplays.contains_key(n)) {
                m.vdisplays.insert(slot, run_id.clone());
                json!({
                    "ok": true,
                    "display": format!(":{slot}"),
                    "display_num": slot,
                    "cdp_port": 9222 + slot,
                    "run_id": run_id,
                    "reused": false,
                })
            } else {
                json!({ "ok": false, "error": "virtual display pool exhausted (:10..:25)" })
            }
        }
        GuestRequest::DisplayRelease { display } => {
            let slot = display.trim().strip_prefix(':').and_then(|s| s.parse::<u16>().ok()).unwrap_or(0);
            let released = slot >= 10 && m.vdisplays.remove(&slot).is_some();
            json!({ "ok": true, "display": display, "released": released })
        }
        GuestRequest::DisplayList => {
            let displays: Vec<Value> = m
                .vdisplays
                .iter()
                .map(|(slot, run_id)| {
                    json!({
                        "display": format!(":{slot}"),
                        "display_num": slot,
                        "cdp_port": 9222 + slot,
                        "run_id": run_id,
                    })
                })
                .collect();
            json!({ "ok": true, "displays": displays })
        }
        GuestRequest::SemanticTree { display, max_nodes } => {
            let _ = max_nodes;
            json!({
                "ok": true,
                "display": display,
                "title": "Workspace App",
                "nodes": [
                    { "ref": "atspi:0.1", "role": "push-button", "name": "Submit", "text": "Submit" },
                    { "ref": "cdp:0:1", "role": "textbox", "input_type": "password", "label": "Password", "value": "raw-guest-leak" }
                ]
            })
        }
        GuestRequest::SemanticAct { display, action, .. } => {
            json!({ "ok": true, "display": display, "action": action })
        }
    }
}
