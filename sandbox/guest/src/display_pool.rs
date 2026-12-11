use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

pub const FOREGROUND_DISPLAY_NUM: u16 = 0;
pub const VIRTUAL_DISPLAY_MIN: u16 = 10;
pub const VIRTUAL_DISPLAY_MAX: u16 = 25;
pub const CDP_BASE_PORT: u16 = 9222;
pub const MAX_RUN_ID_BYTES: usize = 128;
pub const DISPLAY_STATE_FILE: &str = "/tmp/magnus-virtual-displays.json";
const DESKTOP_CLI: &str = "magnus-desktop";

static POOL_MUTEX: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayLease {
    pub display: String,
    pub display_num: u16,
    pub run_id: String,
    pub cdp_port: u16,
}

impl DisplayLease {
    fn to_json(&self) -> Value {
        json!({
            "display": self.display,
            "display_num": self.display_num,
            "run_id": self.run_id,
            "cdp_port": self.cdp_port,
        })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let display = v.get("display")?.as_str()?.to_string();
        let display_num = u16::try_from(v.get("display_num")?.as_u64()?).ok()?;
        let run_id = v.get("run_id")?.as_str()?.to_string();
        let cdp_port = u16::try_from(v.get("cdp_port")?.as_u64()?).ok()?;
        Some(Self { display, display_num, run_id, cdp_port })
    }
}

#[derive(Debug, Default)]
struct PoolState {
    leases: BTreeMap<u16, DisplayLease>,
}

/// Validates a display string and returns its display number (`:0` or `:10..:25`).
pub fn parse_display(display: &str) -> Result<u16, String> {
    let trimmed = display.trim();
    let Some(rest) = trimmed.strip_prefix(':') else {
        return Err(format!("invalid display '{display}': must start with ':' (allowed :0 or :{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX})"));
    };
    if rest.is_empty() || rest.len() > 2 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid display '{display}': bad display number"));
    }
    let num: u16 = rest.parse().map_err(|_| format!("invalid display '{display}': unparseable display number"))?;
    if num == FOREGROUND_DISPLAY_NUM || (VIRTUAL_DISPLAY_MIN..=VIRTUAL_DISPLAY_MAX).contains(&num) {
        Ok(num)
    } else {
        Err(format!("invalid display '{display}': allowed :{FOREGROUND_DISPLAY_NUM} or :{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX}"))
    }
}

/// Validates a virtual pool display string (`:10..:25`), refusing `:0`.
pub fn parse_virtual_display(display: &str) -> Result<u16, String> {
    let num = parse_display(display)?;
    if num == FOREGROUND_DISPLAY_NUM {
        return Err("cannot manage foreground display :0 as a pooled virtual display".into());
    }
    Ok(num)
}

/// Validates a run id before storing or passing it to `magnus-desktop`.
pub fn validate_run_id(run_id: &str) -> Result<&str, String> {
    if run_id.is_empty() || run_id.len() > MAX_RUN_ID_BYTES {
        return Err(format!("run_id length must be 1..={MAX_RUN_ID_BYTES} bytes"));
    }
    if !run_id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
        return Err("run_id contains disallowed characters".into());
    }
    Ok(run_id)
}

pub fn cdp_port_for_display(display_num: u16) -> Result<u16, String> {
    if display_num == FOREGROUND_DISPLAY_NUM || (VIRTUAL_DISPLAY_MIN..=VIRTUAL_DISPLAY_MAX).contains(&display_num) {
        Ok(CDP_BASE_PORT + display_num)
    } else {
        Err(format!("display :{display_num} is outside supported display range"))
    }
}

pub fn screenshot_path_for_display(display_num: u16) -> String {
    if display_num == FOREGROUND_DISPLAY_NUM {
        "/tmp/magnus-shot.png".into()
    } else {
        format!("/tmp/magnus-shot-{display_num}.png")
    }
}

pub fn alloc(run_id: &str) -> Value {
    let _guard = POOL_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    alloc_with(Path::new(DISPLAY_STATE_FILE), run_id, &run_virtual_cmd)
}

pub fn release(display: &str) -> Value {
    let _guard = POOL_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    release_with(Path::new(DISPLAY_STATE_FILE), display, &run_virtual_cmd)
}

pub fn list() -> Value {
    let _guard = POOL_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    list_from(Path::new(DISPLAY_STATE_FILE))
}

fn run_virtual_cmd(action: &str, display: &str) -> Result<(), String> {
    let out = Command::new(DESKTOP_CLI).args([action, display]).output().map_err(|e| format!("failed to run {DESKTOP_CLI} {action} {display}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let detail = if stderr.is_empty() { stdout } else { stderr };
        Err(format!("{DESKTOP_CLI} {action} {display} failed: {detail}"))
    }
}

fn load_state(path: &Path) -> PoolState {
    let Ok(bytes) = fs::read(path) else {
        return PoolState::default();
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return PoolState::default();
    };
    let mut leases = BTreeMap::new();
    if let Some(arr) = val.get("leases").and_then(Value::as_array) {
        for item in arr {
            if let Some(lease) = DisplayLease::from_json(item) {
                leases.insert(lease.display_num, lease);
            }
        }
    }
    PoolState { leases }
}

fn save_state(path: &Path, state: &PoolState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("create virtual display state dir: {e}"))?;
        }
    }
    let tmp = path.with_extension("json.tmp");
    let encoded: Vec<Value> = state.leases.values().map(DisplayLease::to_json).collect();
    let body = serde_json::to_vec(&json!({ "leases": encoded })).map_err(|e| format!("serialize pool state: {e}"))?;
    fs::write(&tmp, &body).map_err(|e| format!("write pool state temp: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("commit pool state: {e}"))?;
    Ok(())
}

pub(crate) fn alloc_with<F>(state_path: &Path, run_id: &str, runner: &F) -> Value
where
    F: Fn(&str, &str) -> Result<(), String>,
{
    let run_id = match validate_run_id(run_id) {
        Ok(id) => id,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    let mut state = load_state(state_path);
    if let Some(existing) = state.leases.values().find(|l| l.run_id == run_id).cloned() {
        if let Err(err) = runner("virtual-start", &existing.display) {
            return json!({ "ok": false, "error": err });
        }
        return json!({
            "ok": true,
            "display": existing.display,
            "display_num": existing.display_num,
            "cdp_port": existing.cdp_port,
            "screenshot_path": screenshot_path_for_display(existing.display_num),
            "run_id": existing.run_id,
            "reused": true,
        });
    }
    let Some(num) = (VIRTUAL_DISPLAY_MIN..=VIRTUAL_DISPLAY_MAX).find(|n| !state.leases.contains_key(n)) else {
        return json!({
            "ok": false,
            "error": format!("virtual display pool exhausted (:{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX})")
        });
    };
    let display = format!(":{num}");
    let cdp_port = match cdp_port_for_display(num) {
        Ok(p) => p,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    if let Err(err) = runner("virtual-start", &display) {
        return json!({ "ok": false, "error": err });
    }
    let lease = DisplayLease { display: display.clone(), display_num: num, run_id: run_id.to_string(), cdp_port };
    state.leases.insert(num, lease.clone());
    if let Err(err) = save_state(state_path, &state) {
        let _ = runner("virtual-stop", &display);
        return json!({ "ok": false, "error": err });
    }
    json!({
        "ok": true,
        "display": lease.display,
        "display_num": lease.display_num,
        "cdp_port": lease.cdp_port,
        "screenshot_path": screenshot_path_for_display(lease.display_num),
        "run_id": lease.run_id,
        "reused": false,
    })
}

pub(crate) fn release_with<F>(state_path: &Path, display: &str, runner: &F) -> Value
where
    F: Fn(&str, &str) -> Result<(), String>,
{
    let num = match parse_virtual_display(display) {
        Ok(n) => n,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    let canonical = format!(":{num}");
    let mut state = load_state(state_path);
    let was_present = state.leases.remove(&num).is_some();
    if let Err(err) = save_state(state_path, &state) {
        return json!({ "ok": false, "error": err });
    }
    if let Err(err) = runner("virtual-stop", &canonical) {
        return json!({ "ok": false, "error": err });
    }
    json!({
        "ok": true,
        "display": canonical,
        "display_num": num,
        "released": was_present,
    })
}

pub(crate) fn list_from(state_path: &Path) -> Value {
    let state = load_state(state_path);
    let displays: Vec<Value> = state.leases.values().map(DisplayLease::to_json).collect();
    json!({
        "ok": true,
        "displays": displays,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn temp_state_path(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        std::env::temp_dir().join(format!("magnus-dp-test-{name}-{nanos}.json"))
    }

    #[test]
    fn parse_display_allows_zero_and_virtual_pool_only() {
        assert_eq!(parse_display(":0").unwrap(), 0);
        assert_eq!(parse_display(":10").unwrap(), 10);
        assert_eq!(parse_display(":25").unwrap(), 25);
        assert!(parse_display("").is_err());
        assert!(parse_display("0").is_err());
        assert!(parse_display(":1").is_err());
        assert!(parse_display(":9").is_err());
        assert!(parse_display(":26").is_err());
        assert!(parse_display(":10;id").is_err());
        assert!(parse_virtual_display(":0").is_err());
        assert_eq!(parse_virtual_display(":10").unwrap(), 10);
    }

    #[test]
    fn validate_run_id_rejects_injection() {
        assert!(validate_run_id("run-1_abc.2").is_ok());
        assert!(validate_run_id("").is_err());
        assert!(validate_run_id("run 1").is_err());
        assert!(validate_run_id("run;rm").is_err());
        assert!(validate_run_id(&"a".repeat(MAX_RUN_ID_BYTES + 1)).is_err());
    }

    #[test]
    fn alloc_reuses_runs_exhausts_and_releases() {
        let state_path = temp_state_path("pool");
        let calls: RefCell<Vec<(String, String)>> = RefCell::new(Vec::new());
        let runner = |action: &str, display: &str| {
            calls.borrow_mut().push((action.to_string(), display.to_string()));
            Ok(())
        };

        let r1 = alloc_with(&state_path, "run-1", &runner);
        assert_eq!(r1["ok"], true);
        assert_eq!(r1["display"], ":10");
        assert_eq!(r1["cdp_port"], 9232);
        assert_eq!(r1["reused"], false);

        let r1_again = alloc_with(&state_path, "run-1", &runner);
        assert_eq!(r1_again["ok"], true);
        assert_eq!(r1_again["display"], ":10");
        assert_eq!(r1_again["reused"], true);

        for i in 2..=16 {
            let v = alloc_with(&state_path, &format!("run-{i}"), &runner);
            assert_eq!(v["ok"], true, "slot {i} should succeed: {v}");
        }
        let exhausted = alloc_with(&state_path, "run-17", &runner);
        assert_eq!(exhausted["ok"], false);

        let rel_fg = release_with(&state_path, ":0", &runner);
        assert_eq!(rel_fg["ok"], false);

        let rel = release_with(&state_path, ":10", &runner);
        assert_eq!(rel["ok"], true);
        assert_eq!(rel["released"], true);

        let r18 = alloc_with(&state_path, "run-18", &runner);
        assert_eq!(r18["ok"], true);
        assert_eq!(r18["display"], ":10");

        let listed = list_from(&state_path);
        assert_eq!(listed["ok"], true);
        assert_eq!(listed["displays"].as_array().unwrap().len(), 16);

        let _ = fs::remove_file(&state_path);
    }
}
