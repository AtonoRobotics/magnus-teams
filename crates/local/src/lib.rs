//! Runs the agent's work on the person's own computer, inside the folders
//! they granted. The server decides what may be attempted. This side decides
//! what a path really is, because only this side can see the symlinks.
pub mod tls;
pub use tls::Trust;
mod capture;
mod confine;
mod control;
mod presence;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const EXEC_LIMIT_SECS: Duration = Duration::from_secs(120);
/// Where macOS keeps its confinement tool, by absolute path so nothing can stand in.
#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
const RETRY_DELAY_SECS: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT_SECS: Duration = Duration::from_secs(15);
const REQUEST_TIMEOUT_SECS: Duration = Duration::from_secs(60);

/// The folders the person granted, each resolved once at startup.
#[derive(Clone, Debug)]
pub struct Folders(Vec<PathBuf>);

impl Folders {
    pub fn new(paths: &[PathBuf]) -> Result<Folders> {
        if paths.is_empty() {
            bail!("grant at least one folder");
        }
        let mut v = vec![];
        for p in paths {
            let real = p.canonicalize().with_context(|| format!("{}", p.display()))?;
            if !real.is_dir() || real.parent().is_none() {
                bail!("{} cannot be granted", real.display());
            }
            if real.to_string_lossy().chars().any(char::is_control) {
                bail!("{} contains control characters and cannot be granted", real.display());
            }
            v.push(real);
        }
        Ok(Folders(v))
    }

    pub fn list(&self) -> Vec<String> {
        self.0.iter().map(|p| p.display().to_string()).collect()
    }

    /// What `path` really is, or a refusal if any part of it leaves the
    /// granted folders. Its last parts may not exist yet.
    pub fn resolve(&self, path: &Path) -> Result<PathBuf> {
        if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
            bail!("{} is not a plain absolute path", path.display());
        }
        let mut existing = path.to_path_buf();
        let mut missing = vec![];
        while existing.symlink_metadata().is_err() {
            let name = existing.file_name().ok_or_else(|| anyhow!("{} has no parent", path.display()))?.to_os_string();
            missing.push(name);
            if !existing.pop() {
                bail!("{} has no parent", path.display());
            }
        }
        // A dangling link fails here, which is the right answer: it points
        // somewhere that cannot be checked.
        let mut real = existing.canonicalize().map_err(|_| refused(path))?;
        if !self.0.iter().any(|f| real.starts_with(f)) {
            return Err(refused(path));
        }
        real.extend(missing.iter().rev());
        Ok(real)
    }

    fn first(&self) -> Result<&PathBuf> {
        self.0.first().ok_or_else(|| anyhow!("no folder is granted"))
    }
}

fn refused(path: &Path) -> anyhow::Error {
    anyhow!("{} is outside the folders this computer granted", path.display())
}

/// Where this computer connects and what it allows.
#[derive(Clone, Debug)]
pub struct Config {
    pub server: String,
    pub token: String,
    pub name: String,
    pub mode: String,
    pub folders: Folders,
    pub bwrap: PathBuf,
    /// While this file exists, the person has told the agent to keep off.
    pub pause_file: Option<PathBuf>,
    pub trust: Trust,
}

/// One job, carried out. The answer is the agent's tool result.
pub async fn run_job(job: &Value, folders: &Folders, bwrap: &Path) -> (bool, String) {
    match job_result(job, folders, bwrap).await {
        Ok(text) => (true, text),
        Err(e) => (false, format!("{e:#}")),
    }
}

async fn job_result(job: &Value, folders: &Folders, bwrap: &Path) -> Result<String> {
    let path = job["path"].as_str().map(|p| folders.resolve(Path::new(p))).transpose()?;
    let need = || path.clone().ok_or_else(|| anyhow!("a path is required"));
    let content = job["content"].as_str().unwrap_or_default();
    match job["op"].as_str().unwrap_or_default() {
        "read" => read(&need()?),
        magnus_local_proto::DOWNLOAD_OP => download(&need()?),
        "write" => write_new(&need()?, content),
        "edit" => overwrite(&need()?, content),
        "delete" => delete(&need()?),
        "exec" => {
            let cwd = job["cwd"].as_str().map(|p| folders.resolve(Path::new(p))).transpose()?.map_or_else(|| folders.first().cloned(), Ok)?;
            exec(job["command"].as_str().context("a command is required")?, &cwd, folders, bwrap, job["network"].as_bool().unwrap_or(false)).await
        }
        "capture" => capture::capture(job["kind"].as_str().context("a kind is required")?, job["seconds"].as_u64(), folders).await,
        op @ ("click" | "type" | "key" | "scroll") => control::act(op, job).await,
        other => bail!("unknown job {other}"),
    }
}

fn read_regular_limited(path: &Path, limit: u64) -> Result<std::result::Result<Vec<u8>, u64>> {
    use std::io::Read;
    let meta = std::fs::metadata(path).with_context(|| path.display().to_string())?;
    if !meta.is_file() {
        bail!("{} is not a regular file", path.display());
    }
    if meta.len() > limit {
        return Ok(Err(meta.len()));
    }
    let f = std::fs::File::open(path).with_context(|| path.display().to_string())?;
    if !f.metadata().with_context(|| path.display().to_string())?.is_file() {
        bail!("{} is not a regular file", path.display());
    }
    let mut buf = Vec::new();
    f.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Ok(Err(buf.len() as u64));
    }
    Ok(Ok(buf))
}

fn read(path: &Path) -> Result<String> {
    let bytes = match read_regular_limited(path, MAX_FILE_BYTES)? {
        Ok(b) => b,
        Err(size) => bail!("{} is {size} bytes, over the limit of {MAX_FILE_BYTES}", path.display()),
    };
    // Within what one answer may carry, and saying so where cut.
    Ok(magnus_local_proto::cut(&String::from_utf8_lossy(&bytes)))
}

/// A file Magnus made, for the person to download: its whole bytes as
/// base64, or a refusal that begins with `TOO_LARGE` past what one answer
/// may carry.
fn download(path: &Path) -> Result<String> {
    use base64::Engine;
    use magnus_local_proto::{MAX_DOWNLOAD_BYTES, TOO_LARGE};
    let bytes = match read_regular_limited(path, MAX_DOWNLOAD_BYTES as u64)? {
        Ok(b) => b,
        Err(size) => bail!("{TOO_LARGE} {} is {size} bytes, over the {MAX_DOWNLOAD_BYTES} one download may be", path.display()),
    };
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// A write that cannot overwrite: this is the one a reviewer may clear alone.
fn write_new(path: &Path, content: &str) -> Result<String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path).with_context(|| format!("{} already exists or cannot be created", path.display()))?;
    f.write_all(content.as_bytes())?;
    Ok(format!("created {}", path.display()))
}

fn overwrite(path: &Path, content: &str) -> Result<String> {
    if !std::fs::metadata(path).with_context(|| path.display().to_string())?.is_file() {
        bail!("{} is not a file", path.display());
    }
    std::fs::write(path, content)?;
    Ok(format!("replaced {}", path.display()))
}

fn delete(path: &Path) -> Result<String> {
    if std::fs::metadata(path).with_context(|| path.display().to_string())?.is_dir() {
        std::fs::remove_dir(path).with_context(|| format!("{} is not empty", path.display()))?;
    } else {
        std::fs::remove_file(path)?;
    }
    Ok(format!("deleted {}", path.display()))
}

/// Runs a command inside OS-enforced confinement: Linux `bwrap` namespaces or
/// macOS `sandbox-exec` Seatbelt `(deny default)`. Fails closed on Windows
/// and unsupported platforms.
#[cfg_attr(not(any(target_os = "linux", target_os = "macos")), allow(unused_variables))]
async fn exec(command: &str, cwd: &Path, folders: &Folders, bwrap: &Path, network: bool) -> Result<String> {
    confine::ensure_exec_supported(std::env::consts::OS)?;
    #[cfg(target_os = "linux")]
    let mut cmd = {
        let mut c = tokio::process::Command::new(bwrap);
        c.args(confine::bubblewrap_args(cwd, folders, command, network));
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = tokio::process::Command::new(SANDBOX_EXEC);
        c.args(["-p", &confine::seatbelt_profile(folders, network), "/bin/sh", "-c", command]).current_dir(cwd);
        c
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        cmd.env_clear().env("PATH", "/usr/bin:/bin").env("HOME", cwd).stdin(Stdio::null()).kill_on_drop(true);
        let out = tokio::time::timeout(EXEC_LIMIT_SECS, cmd.output())
            .await
            .map_err(|_| anyhow!("the command ran past {EXEC_LIMIT_SECS:?} and was stopped"))?
            .context("the confinement did not start")?;
        let text = output_text(&out.stdout, &out.stderr);
        if !out.status.success() {
            bail!("exit {}: {text}", out.status.code().unwrap_or(-1));
        }
        Ok(text)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    bail!("commands cannot be confined on {} yet, so they do not run", std::env::consts::OS)
}

/// A command's output and errors as its answer's words: within what one
/// answer may carry, and saying where they were cut, as a read does.
pub(crate) fn output_text(stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(stderr));
    magnus_local_proto::cut(&text)
}

fn build_http_client(trust: &Trust) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder().connect_timeout(CONNECT_TIMEOUT_SECS).timeout(REQUEST_TIMEOUT_SECS).redirect(reqwest::redirect::Policy::none());
    Ok(tls::apply(builder, trust)?.build()?)
}

/// Connects and works through jobs one at a time until the process ends.
/// One at a time also means no job's symlink can race another job's check.
pub async fn serve(cfg: Config) -> Result<()> {
    let http = build_http_client(&cfg.trust)?;
    // The system names the rules its folders' paths follow.
    let register = json!({ "name": cfg.name, "mode": cfg.mode, "folders": cfg.folders.list(), "os": std::env::consts::OS });
    let reply: Value = http.post(format!("{}/v1/local/computers", cfg.server)).bearer_auth(&cfg.token).json(&register).send().await?.error_for_status()?.json().await?;
    let id = reply["id"].as_str().context("the server gave no id")?.to_string();
    loop {
        if let Err(e) = next(&http, &cfg, &id).await {
            // A refused session never comes back: sign-out ended it, or the
            // server did. The agent stops instead of asking for ever.
            if signed_out(&e) {
                return Err(e.context("the session ended, so this computer stopped working for it"));
            }
            eprintln!("magnus-local: {e:#}");
            tokio::time::sleep(RETRY_DELAY_SECS).await;
        }
    }
}

/// Whether the server refused the session itself (401), not just this request.
fn signed_out(e: &anyhow::Error) -> bool {
    e.chain().filter_map(|c| c.downcast_ref::<reqwest::Error>()).any(|r| r.status() == Some(reqwest::StatusCode::UNAUTHORIZED))
}

async fn next(http: &reqwest::Client, cfg: &Config, id: &str) -> Result<()> {
    let active = presence::in_use(cfg.pause_file.as_deref());
    let r = http.get(format!("{}/v1/local/computers/{id}/next?active={active}", cfg.server)).bearer_auth(&cfg.token).send().await?.error_for_status()?;
    if r.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(());
    }
    let job: Value = r.json().await?;
    // Between asking and being given it, the person may have sat down.
    if job["resumed"] != json!(true) && presence::in_use(cfg.pause_file.as_deref()) {
        http.post(format!("{}/v1/local/computers/{id}/result", cfg.server))
            .bearer_auth(&cfg.token)
            .json(&json!({ "job": job["id"], "ok": false, "text": "", "busy": true }))
            .send()
            .await?
            .error_for_status()?;
        return Ok(());
    }
    let (ok, text) = run_job(&job, &cfg.folders, &cfg.bwrap).await;
    let done = json!({ "job": job["id"], "ok": ok, "text": text });
    http.post(format!("{}/v1/local/computers/{id}/result", cfg.server)).bearer_auth(&cfg.token).json(&done).send().await?.error_for_status()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf, Folders) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let granted = root.join("granted");
        let outside = root.join("outside");
        std::fs::create_dir_all(&granted).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let folders = Folders::new(std::slice::from_ref(&granted)).unwrap();
        (dir, granted, outside, folders)
    }

    #[test]
    fn a_path_inside_resolves_even_before_it_exists() {
        let (_d, granted, _o, f) = setup();
        assert_eq!(f.resolve(&granted.join("a/b.txt")).unwrap(), granted.join("a/b.txt"));
    }

    #[test]
    fn leaving_the_folder_is_refused_every_way() {
        let (_d, granted, outside, f) = setup();
        std::fs::write(outside.join("secret"), "x").unwrap();
        symlink(&outside, granted.join("dir")).unwrap();
        symlink(outside.join("secret"), granted.join("file")).unwrap();
        symlink(outside.join("gone"), granted.join("dangling")).unwrap();
        for p in [
            outside.join("secret"),
            granted.join("../outside/secret"),
            granted.join("dir/secret"),
            granted.join("dir/new"),
            granted.join("file"),
            granted.join("dangling"),
            PathBuf::from("relative"),
        ] {
            assert!(f.resolve(&p).is_err(), "{} was allowed", p.display());
        }
    }

    #[test]
    fn a_link_inside_the_folder_that_stays_inside_works() {
        let (_d, granted, _o, f) = setup();
        std::fs::write(granted.join("real"), "x").unwrap();
        symlink(granted.join("real"), granted.join("link")).unwrap();
        assert_eq!(f.resolve(&granted.join("link")).unwrap(), granted.join("real"));
    }

    /// A file longer than one answer may carry arrives cut, and says so.
    #[test]
    fn a_long_file_is_read_cut_and_says_so() {
        let (_d, granted, _o, _f) = setup();
        let file = granted.join("long.txt");
        std::fs::write(&file, "x".repeat(magnus_local_proto::MAX_TEXT_BYTES + 10)).unwrap();
        let text = read(&file).unwrap();
        assert!(text.len() < magnus_local_proto::MAX_TEXT_BYTES + 200);
        assert!(text.ends_with("are shown]"), "{}", &text[text.len() - 100..]);
    }

    /// A download is the file's whole bytes, binary included, never cut and
    /// never read as text; past what one answer carries it is refused.
    #[test]
    fn a_download_is_the_whole_file_or_refused_as_too_large() {
        use base64::Engine;
        use magnus_local_proto::{MAX_DOWNLOAD_BYTES, MAX_TEXT_BYTES, TOO_LARGE};
        let (_d, granted, _o, _f) = setup();
        let file = granted.join("made.bin");
        let bytes: Vec<u8> = (0..MAX_TEXT_BYTES + 10).map(|i| (i % 256) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let got = base64::engine::general_purpose::STANDARD.decode(download(&file).unwrap()).unwrap();
        assert!(got == bytes, "the download was not the file's bytes");
        std::fs::write(&file, vec![0u8; MAX_DOWNLOAD_BYTES + 1]).unwrap();
        let why = format!("{:#}", download(&file).unwrap_err());
        assert!(why.starts_with(TOO_LARGE), "{why}");
    }

    /// A command's output past what one answer carries is cut by bytes, and
    /// says so, as a read does.
    #[test]
    fn long_command_output_is_cut_by_bytes_and_says_so() {
        use magnus_local_proto::MAX_TEXT_BYTES;
        let wide = "é".repeat(MAX_TEXT_BYTES);
        let text = output_text(wide.as_bytes(), b"");
        assert!(text.len() < MAX_TEXT_BYTES + 200, "{} bytes came back", text.len());
        assert!(text.ends_with("are shown]"), "{}", &text[text.len() - 100..]);
        assert_eq!(output_text(b"out\n", b"err"), "out\nerr");
    }

    #[test]
    fn a_folder_that_is_the_filesystem_root_cannot_be_granted() {
        assert!(Folders::new(&[PathBuf::from("/")]).is_err());
    }

    #[tokio::test]
    async fn a_new_file_never_overwrites() {
        let (_d, granted, _o, f) = setup();
        let target = granted.join("new.txt");
        let job = json!({ "op": "write", "path": target, "content": "one" });
        assert!(run_job(&job, &f, Path::new("bwrap")).await.0);
        let again = json!({ "op": "write", "path": target, "content": "two" });
        assert!(!run_job(&again, &f, Path::new("bwrap")).await.0);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "one");
    }

    /// A server that registers the computer, then refuses its session.
    async fn refusing_server() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = l.accept().await else { return };
                tokio::spawn(async move {
                    let (mut buf, mut chunk) = (vec![], [0u8; 4096]);
                    loop {
                        let k = s.read(&mut chunk).await.unwrap_or(0);
                        if k == 0 {
                            return;
                        }
                        buf.extend_from_slice(&chunk[..k]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        let Some(end) = text.find("\r\n\r\n") else { continue };
                        let len = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        if buf.len() < end + 4 + len {
                            continue;
                        }
                        let (status, body) =
                            if text.starts_with("POST /v1/local/computers ") { ("200 OK", r#"{"id":"c1"}"#) } else { ("401 Unauthorized", r#"{"error":"signed out"}"#) };
                        let reply = format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                        let _ = s.write_all(reply.as_bytes()).await;
                        return;
                    }
                });
            }
        });
        format!("http://{addr}")
    }

    /// Signed out (sign-out, or the server ended the session): the agent
    /// stops, instead of asking every two seconds for ever.
    #[tokio::test]
    async fn a_refused_session_stops_the_agent() {
        let (_d, _granted, _o, folders) = setup();
        let cfg = Config {
            server: refusing_server().await,
            token: "t".into(),
            name: "desk".into(),
            mode: "ask".into(),
            folders,
            bwrap: "bwrap".into(),
            pause_file: None,
            trust: Trust::PublicRoots,
        };
        let Ok(Err(e)) = tokio::time::timeout(Duration::from_secs(10), serve(cfg)).await else { panic!("the agent kept asking after its session was refused") };
        assert!(signed_out(&e), "it stopped for another reason: {e:#}");
    }

    #[test]
    fn a_command_sees_only_the_system_and_the_granted_folders() {
        let (_d, granted, _o, f) = setup();
        let args = confine::bubblewrap_args(&granted, &f, "ls", false);
        assert!(args.contains(&"--unshare-all".to_string()));
        let binds: Vec<&String> = args.windows(2).filter(|w| w[0] == "--bind").map(|w| &w[1]).collect();
        assert_eq!(binds, vec![&granted.display().to_string()]);
    }

    #[cfg(unix)]
    #[test]
    fn folders_reject_control_characters() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("bad\ndir");
        std::fs::create_dir(&bad).unwrap();
        let err = Folders::new(&[bad]).unwrap_err();
        assert!(err.to_string().contains("control characters"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn read_and_download_refuse_non_regular_files() {
        let (_d, granted, _o, _f) = setup();
        let sub = granted.join("sub");
        std::fs::create_dir(&sub).unwrap();
        assert!(read(&sub).unwrap_err().to_string().contains("not a regular file"));
        assert!(download(&sub).unwrap_err().to_string().contains("not a regular file"));

        let fifo = granted.join("pipe");
        let st = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
        assert!(st.success());
        assert!(read(&fifo).unwrap_err().to_string().contains("not a regular file"));
        assert!(download(&fifo).unwrap_err().to_string().contains("not a regular file"));
    }

    #[tokio::test]
    async fn http_client_refuses_redirects_so_bearer_tokens_are_not_forwarded() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let target_hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = target_hits.clone();
        let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = l2.local_addr().unwrap();
        let s2 = tokio::spawn(async move {
            while let Ok((mut s, _)) = l2.accept().await {
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await;
            }
        });

        let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr1 = l1.local_addr().unwrap();
        let s1 = tokio::spawn(async move {
            if let Ok((mut s, _)) = l1.accept().await {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                let reply = format!("HTTP/1.1 302 Found\r\nLocation: http://{addr2}/leak\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });

        let client = build_http_client(&Trust::PublicRoots).unwrap();
        let resp = client.get(format!("http://{addr1}/start")).bearer_auth("secret-token").send().await.unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::FOUND);
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
        s1.abort();
        s2.abort();
    }
}
