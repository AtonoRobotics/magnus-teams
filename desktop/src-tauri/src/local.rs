//! This computer, connected to the person's Magnus: `magnus-local` runs
//! beside the app while it runs, its window open or not (`background.rs`),
//! inside the folders the person granted.
//! The connection is kept for that person at that server (`session::key`),
//! so another person signing in here never inherits it; the running agent
//! belongs to the session and ends with it.
use crate::session::Session;
use crate::{App, Res};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use tauri::State;

const BINARY: &str = "magnus-local";
/// Where an older app kept one connection for the whole computer, whoever
/// made it. It is removed, never used: nothing says whose it was.
const UNKEYED_FILE: &str = "local-computer.json";
const PAUSE_FILE: &str = "local-paused";
const MAX_FOLDERS: usize = 32;

#[derive(Serialize, Deserialize, Clone)]
pub struct Connection {
    name: String,
    mode: String,
    folders: Vec<String>,
}

#[cfg(test)]
impl Connection {
    pub fn for_test() -> Connection {
        Connection { name: "desk".into(), mode: "ask".into(), folders: vec![] }
    }
}

/// The running agent. It goes when its connection does. A plain process,
/// because the commands that start it run on the interface thread, which
/// has no async runtime.
pub struct Agent(Child);

#[cfg(test)]
impl Agent {
    pub fn id(&self) -> u32 {
        self.0.id()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn dir() -> Res<PathBuf> {
    let d = dirs::config_dir().ok_or("this computer has no settings folder")?.join("magnus");
    crate::store::ensure_private_dir(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn saved_file(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("local-computer-{key}.json"))
}

/// The connection kept for the person `key` names, if any.
fn saved(dir: &Path, key: &str) -> Option<Connection> {
    serde_json::from_slice(&std::fs::read(saved_file(dir, key)).ok()?).ok()
}

fn save(dir: &Path, key: &str, c: &Connection) -> Res<()> {
    let body = serde_json::to_vec(c).map_err(|e| e.to_string())?;
    std::fs::write(saved_file(dir, key), body).map_err(|e| e.to_string())
}

fn forget(file: &Path) -> Res<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn check(c: &Connection) -> Res<()> {
    if c.name.trim().is_empty() {
        return Err("Give this computer a name.".into());
    }
    if !["ask", "allow", "never"].contains(&c.mode.as_str()) {
        return Err("That is not one of the choices.".into());
    }
    if c.folders.is_empty() || c.folders.len() > MAX_FOLDERS {
        return Err(format!("Name between 1 and {MAX_FOLDERS} folders."));
    }
    for f in &c.folders {
        if f.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err("A folder name cannot carry control characters.".into());
        }
        let p = Path::new(f);
        if p.parent().is_none() {
            return Err("Pick a folder under this computer, not the whole drive.".into());
        }
        if !p.is_absolute() || !p.is_dir() {
            return Err(format!("{f} is not a folder on this computer."));
        }
    }
    Ok(())
}

/// Beside the app when installed (`magnus-local.exe` on Windows); in debug
/// builds only, falls back to PATH. Release builds never resolve from PATH
/// because the child receives the session token and device mTLS private key.
fn binary() -> Res<PathBuf> {
    let file = format!("{BINARY}{}", std::env::consts::EXE_SUFFIX);
    if let Some(sibling) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(&file))).filter(|p| p.exists()) {
        return Ok(sibling);
    }
    #[cfg(debug_assertions)]
    {
        Ok(PathBuf::from(file))
    }
    #[cfg(not(debug_assertions))]
    {
        Err(format!("{file} is missing beside the Magnus app"))
    }
}

pub fn launch(mut command: Command) -> Res<Agent> {
    // A console program started from a windowed one opens a console window.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn().map(Agent).map_err(|e| format!("The local agent could not start: {e}"))
}

/// A folder as the page offers it: `~/Documents` is this person's
/// Documents folder wherever the system keeps it (OneDrive's, on Windows),
/// and any other `~/` path is under their home folder.
fn expand(folder: &str, home: Option<PathBuf>, known: &dyn Fn(&str) -> Option<PathBuf>) -> String {
    let Some(rest) = folder.strip_prefix("~/").or_else(|| folder.strip_prefix("~\\")).or_else(|| (folder == "~").then_some("")) else { return folder.to_string() };
    known(rest).or_else(|| home.map(|h| if rest.is_empty() { h } else { h.join(rest) })).map_or_else(|| folder.to_string(), |p| p.display().to_string())
}

fn known_folder(name: &str) -> Option<PathBuf> {
    match name {
        "Documents" => dirs::document_dir(),
        "Desktop" => dirs::desktop_dir(),
        "Downloads" => dirs::download_dir(),
        _ => None,
    }
}

/// What the system calls this computer, as a name to start from.
fn computer_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|k| std::env::var(k).ok())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|h| h.trim().to_string())
        .unwrap_or_default()
}

/// A folder the person picks with the system's own dialog.
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Res<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder()).await.map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

fn spawn(app: &App, c: &Connection) -> Res<Agent> {
    let (url, token, pin, device) = app.local_session()?;
    let mut command = Command::new(binary()?);
    command.arg("--server").arg(&url).arg("--name").arg(&c.name).arg("--mode").arg(&c.mode).arg("--pause-file").arg(dir()?.join(PAUSE_FILE));
    for f in &c.folders {
        command.arg("--folder").arg(f);
    }
    if let Some(p) = pin {
        command.arg("--pin").arg(p);
    }
    if let Some((cert, key)) = device {
        command.env("MAGNUS_LOCAL_DEVICE_CERT", cert).env("MAGNUS_LOCAL_DEVICE_KEY", key);
    }
    command.env("MAGNUS_LOCAL_TOKEN", token);
    launch(command)
}

/// Takes a connection that ended off the books.
fn running(slot: &mut Option<(Agent, Connection)>) -> Option<&Connection> {
    if slot.as_mut().is_some_and(|(agent, _)| !matches!(agent.0.try_wait(), Ok(None))) {
        *slot = None;
    }
    slot.as_ref().map(|(_, c)| c)
}

/// The signed-in person's saved connection, started again if it is not
/// running: when the app starts, and whenever the page asks.
pub fn resume(app: &App) -> Res<()> {
    let dir = dir()?;
    forget(&dir.join(UNKEYED_FILE))?;
    let mut slot = app.person.local();
    if running(&mut slot).is_none() {
        if let Some(c) = Session::key_of(&app.store).and_then(|k| saved(&dir, &k)) {
            if let Ok(child) = spawn(app, &c) {
                *slot = Some((child, c));
            }
        }
    }
    Ok(())
}

/// Whether this computer is connected now.
pub fn connected(app: &App) -> bool {
    running(&mut app.person.local()).is_some()
}

/// Ends this computer's connection without forgetting it: the app is
/// quitting, and the connection comes back when it starts again.
pub fn end(app: &App) {
    *app.person.local() = None;
}

/// What this computer is doing.
#[tauri::command]
pub fn local_state(app: State<'_, App>) -> Res<Value> {
    resume(&app)?;
    let dir = dir()?;
    let mut slot = app.person.local();
    let paused = dir.join(PAUSE_FILE).exists();
    let name = running(&mut slot).map(|c| c.name.clone());
    Ok(json!({ "running": name.is_some(), "name": name, "paused": paused, "suggested_name": computer_name() }))
}

#[tauri::command]
pub fn local_start(app: State<'_, App>, name: String, mode: String, folders: Vec<String>) -> Res<()> {
    let folders = folders.iter().map(|f| expand(f.trim(), dirs::home_dir(), &known_folder)).collect();
    let c = Connection { name: name.trim().to_string(), mode, folders };
    check(&c)?;
    let key = Session::key_of(&app.store).ok_or("signed out")?;
    let child = spawn(&app, &c)?;
    save(&dir()?, &key, &c)?;
    *app.person.local() = Some((child, c));
    Ok(())
}

/// The agent stays off this computer while the file exists.
#[tauri::command]
pub fn local_pause(paused: bool) -> Res<()> {
    let file = dir()?.join(PAUSE_FILE);
    if paused {
        std::fs::write(file, b"").map_err(|e| e.to_string())
    } else {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[tauri::command]
pub fn local_stop(app: State<'_, App>) -> Res<()> {
    if let Some(key) = Session::key_of(&app.store) {
        forget(&saved_file(&dir()?, &key))?;
    }
    *app.person.local() = None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection(folders: Vec<String>) -> Connection {
        Connection { name: "desk".into(), mode: "ask".into(), folders }
    }

    // No runtime here, as on the interface thread: a tokio process would
    // panic and take the app down with it.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_agent_starts_without_a_runtime_and_goes_with_its_connection() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let Ok(mut agent) = launch(command) else { panic!("it did not start") };
        assert!(matches!(agent.0.try_wait(), Ok(None)));
        let process = format!("/proc/{}", agent.0.id());
        drop(agent);
        assert!(!Path::new(&process).exists());
    }

    /// One person's connection is theirs at that server: another person
    /// signing in on this computer finds none, and the old unkeyed file
    /// goes without being used.
    #[test]
    fn a_saved_connection_is_one_persons() {
        let dir = tempfile_dir();
        let (ana, ben) = (crate::session::key("https://s", "ana"), crate::session::key("https://s", "ben"));
        let c = Connection { name: "desk".into(), mode: "allow".into(), folders: vec!["/home/ana".into()] };
        save(&dir, &ana, &c).unwrap();
        assert!(saved(&dir, &ben).is_none(), "the next person inherited the last one's folders");
        assert_eq!(saved(&dir, &ana).map(|c| c.folders), Some(vec!["/home/ana".to_string()]));
        std::fs::write(dir.join(UNKEYED_FILE), serde_json::to_vec(&c).unwrap()).unwrap();
        forget(&dir.join(UNKEYED_FILE)).unwrap();
        assert!(!dir.join(UNKEYED_FILE).exists());
        forget(&saved_file(&dir, &ana)).unwrap();
        assert!(saved(&dir, &ana).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tempfile_dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!("magnus-local-test-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_folder_under_home_is_the_persons_own() {
        let home = Some(PathBuf::from("/home/ana"));
        let known = |n: &str| (n == "Documents").then(|| PathBuf::from("/home/ana/OneDrive/Documents"));
        assert_eq!(expand("~/Documents", home.clone(), &known), "/home/ana/OneDrive/Documents");
        assert_eq!(expand("~/Projects", home.clone(), &known), Path::new("/home/ana").join("Projects").display().to_string());
        assert_eq!(expand("~", home.clone(), &known), "/home/ana");
        assert_eq!(expand("/srv/data", home, &known), "/srv/data");
        assert_eq!(expand("~/Projects", None, &|_| None), "~/Projects", "with no home it stays as typed, and is refused as not a folder");
    }

    #[test]
    fn only_real_folders_can_be_granted() {
        let d = std::env::temp_dir().to_string_lossy().to_string();
        assert!(check(&connection(vec![d])).is_ok());
        assert!(check(&connection(vec![])).is_err());
        assert!(check(&connection(vec!["relative/path".into()])).is_err());
        assert!(check(&connection(vec!["/no/such/folder/here".into()])).is_err());
        assert!(check(&connection(vec!["/".into()])).is_err());
        assert!(check(&connection(vec!["/tmp/bad\nline".into()])).is_err());
    }
}
