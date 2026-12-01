//! A browser through the proxy's TLS, as a throwaway VM's browser reaches it.

use super::*;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[test]
fn a_host_keeps_its_leaf_across_connections() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let leaves = Leaves::default();
    let first = leaves.server_config(&vault, "a", "site.test").unwrap();
    assert!(Arc::ptr_eq(&first, &leaves.server_config(&vault, "a", "Site.Test").unwrap()), "a second connection to the host got a new certificate");
    assert!(!Arc::ptr_eq(&first, &leaves.server_config(&vault, "a", "other.test").unwrap()), "two hosts share a certificate");
    assert!(!Arc::ptr_eq(&first, &leaves.server_config(&vault, "b", "site.test").unwrap()), "two computers share a certificate");
}

async fn head(r: &mut (impl tokio::io::AsyncBufRead + Unpin)) -> String {
    let mut all = String::new();
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            return all;
        }
        all.push_str(&line);
    }
}

/// Every request is answered with this page, over the proxy's own TLS.
async fn proxy(listener: tokio::net::TcpListener, vault: Arc<Vault>, leaves: Arc<Leaves>) {
    const PAGE: &str = "<html><head><title>Through the proxy</title></head><body><p>through the proxy</p></body></html>";
    loop {
        let Ok((conn, _)) = listener.accept().await else { return };
        let (vault, leaves) = (vault.clone(), leaves.clone());
        tokio::spawn(async move {
            let mut s = BufReader::new(conn);
            let first = head(&mut s).await;
            let Some(target) = first.strip_prefix("CONNECT ").and_then(|t| t.split_whitespace().next()) else { return };
            let host = target.rsplit_once(':').map(|(h, _)| h.to_string()).unwrap_or_default();
            if s.get_mut().write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.is_err() {
                return;
            }
            let Ok(tls) = leaves.server_config(&vault, "probe", &host) else { return };
            let Ok(t) = tokio_rustls::TlsAcceptor::from(tls).accept(s).await else { return };
            let mut t = BufReader::new(t);
            head(&mut t).await;
            let reply = format!("HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{PAGE}", PAGE.len());
            let _ = t.get_mut().write_all(reply.as_bytes()).await;
            let _ = t.get_mut().shutdown().await;
        });
    }
}

/// The browser sidecar in its VM mode, with the Chromium `MAGNUS_TEST_CHROMIUM`
/// names; skipped where none is named.
#[tokio::test]
async fn a_throwaway_browser_opens_an_https_page_through_the_proxy() {
    let Ok(chrome) = std::env::var("MAGNUS_TEST_CHROMIUM") else { return };
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(Vault::open(&dir.path().join("vault")).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(proxy(listener, vault, Arc::new(Leaves::default())));
    let socket = dir.path().join("b.sock");
    let sidecar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../browser/sidecar.js");
    let mut child = tokio::process::Command::new("node")
        .arg(sidecar)
        .arg("--socket")
        .arg(&socket)
        .env("MAGNUS_CHROMIUM", chrome)
        .env("MAGNUS_VM_PROFILE", dir.path().join("profile"))
        .env("MAGNUS_VM_PROXY", format!("http://127.0.0.1:{port}"))
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut conn = None;
    for _ in 0..100 {
        if let Ok(c) = tokio::net::UnixStream::connect(&socket).await {
            conn = Some(c);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let mut conn = conn.expect("the sidecar did not start");
    conn.write_all(b"{\"op\":\"navigate\",\"run\":\"vm\",\"url\":\"https://example.com/\"}\n").await.unwrap();
    let mut reply = String::new();
    tokio::time::timeout(std::time::Duration::from_secs(60), conn.read_to_string(&mut reply)).await.expect("the browser did not answer").unwrap();
    let _ = child.kill().await;
    assert!(reply.contains("Title: Through the proxy"), "the page did not open: {reply}");
}
