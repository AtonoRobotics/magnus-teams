use super::*;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn serve_sets_owner_only_socket_permissions_and_handles_hello() {
    let socket = std::env::temp_dir().join(format!("magnus-proto-perm-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&socket);
    let path = socket.clone();
    let srv = tokio::spawn(async move {
        let _ = serve(&path, |req, mut sink| async move {
            match req {
                Request::Hello {} => sink.send(&Event::Hello { contract: CONTRACT.into(), adapter: "t".into(), version: "1".into() }).await,
                _ => Ok(()),
            }
        })
        .await;
    });
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let mode = std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let mut call = Call::open(&socket, Request::Hello {}).await.unwrap();
    assert!(matches!(call.next().await.unwrap(), Some(Event::Hello { .. })));
    srv.abort();
    let _ = std::fs::remove_file(&socket);
}

#[tokio::test]
async fn read_request_line_bounded_rejects_oversized_lines() {
    let ok_data = b"{\"contract\":\"magnus.adapter/1\",\"method\":\"hello\",\"params\":{}}\n";
    let ok = read_request_line_bounded(&ok_data[..], 128).await.unwrap();
    assert!(ok.is_some());
    let oversized = [b'a'; 200];
    let err = read_request_line_bounded(&oversized[..], 128).await.unwrap_err();
    assert!(err.to_string().contains("exceeds 128 bytes"), "{err}");
}

#[test]
fn sse_frames_handles_split_utf8_crlf_and_bounds() {
    let mut frames = SseFrames::with_max_bytes(128);
    let rocket = "🚀".as_bytes(); // 4 bytes: F0 9F 9A 80
    let prefix = b": keepalive\r\n\r\ndata: {\"t\":\"";
    let suffix = b"\"}\r\n\r\ndata: {\"t\":\"lf\"}\n\n";
    frames.push(&[prefix, &rocket[..2]].concat()).unwrap();
    assert_eq!(frames.next_data(), None);
    frames.push(&[&rocket[2..], suffix].concat()).unwrap();
    assert_eq!(frames.next_data().as_deref(), Some("{\"t\":\"🚀\"}"));
    assert_eq!(frames.next_data().as_deref(), Some("{\"t\":\"lf\"}"));
    assert_eq!(frames.next_data(), None);

    let err = frames.push(&[b'x'; 129]).unwrap_err();
    assert!(err.contains("exceeded 128 bytes"), "{err}");
}
