use super::*;

/// A connector's answer line past the limit is refused, not read on.
#[tokio::test]
async fn an_endless_answer_is_no_answer() {
    let mut ok: &[u8] = b"{\"id\":1}\nrest";
    assert_eq!(super::answer_line(&mut ok, 16).await.ok().as_deref(), Some("{\"id\":1}\n"));
    let mut long: &[u8] = b"0123456789abcdefghij\n";
    assert!(super::answer_line(&mut long, 16).await.is_err(), "a line over the limit was read");
}

/// A call that has its token and waits for the instances while a stop
/// covering it takes them first (the kill switch, Disconnect, deletion)
/// boots nothing and sends nothing once the stop has run. Here the
/// lock is held, the stop waits on it first and the call after, as the
/// lock's queue is first come, first served; this server has no
/// sandbox, so a call that went on to boot would say so.
#[tokio::test(flavor = "current_thread")]
async fn a_call_waiting_while_its_microvm_is_stopped_boots_nothing() {
    let d = tempfile::tempdir().unwrap();
    let b = Arc::new(Brokered::new(None, Cfg::default(), d.path()));
    let hex = "0a".repeat(32);
    let c: Connector = toml::from_str(&format!(
        "name = \"mail\"\ntransport = \"brokered\"\nurl = \"sha256:{hex}\"\naudience = \"private\"\nlabel = \"private+untrusted\"\nhosts = [\"api.example\"]"
    ))
    .unwrap();
    b.listed.lock().await.insert(hex, vec![json!({ "name": "fetch", "inputSchema": { "type": "object" } })]);
    // Another person's microVM is booting.
    let booting = b.instances.lock().await;
    // Alice's call took her token (and the count of stops) first.
    let (alice, bob) = (AccountRef::primary("alice"), AccountRef::primary("bob"));
    let stops = b.generation("mail", &alice);
    let (b1, b2, a1, a2) = (b.clone(), b.clone(), alice.clone(), alice.clone());
    let stop = tokio::spawn(async move { b1.stop(Some("mail"), Whose::Account(&a1)).await });
    tokio::task::yield_now().await;
    let call = tokio::spawn(async move {
        let fence = || if b2.generation("mail", &a2) == stops { Ok(()) } else { Err("stopped while this call waited".to_string()) };
        b2.call(&c, &a2, Some("tok"), None, "fetch", &json!({}), &fence).await
    });
    tokio::task::yield_now().await;
    drop(booting);
    stop.await.unwrap();
    match call.await.unwrap() {
        Err(CallError::NotSent(e)) => assert!(e.contains("stopped while this call waited") && !e.contains("[sandbox]"), "{e}"),
        other => panic!("{:?}", other.err()),
    }
    assert!(b.instances.lock().await.is_empty());
    // Another person's calls are not fenced by her stop.
    assert_eq!(b.generation("mail", &bob), 0);
    assert_eq!(b.generation("mail", &alice), 1);
    b.stop(None, Whose::Everyone).await;
    assert_eq!((b.generation("mail", &bob), b.generation("drive", &alice), b.generation("mail", &alice)), (1, 1, 2));
}

/// A server that answers a tool call with an error may have acted
/// before it failed: the outcome is unknown, never "not sent". An error
/// answer to the handshake or the list changed nothing. Before, every
/// error answer was "not sent", and a send could be tried again.
#[tokio::test]
async fn a_tool_call_answered_with_an_error_has_an_unknown_outcome() {
    for (method, unknown) in [("tools/call", true), ("tools/list", false), ("initialize", false)] {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let (r, w) = ours.into_split();
        let mut s = Session { r: BufReader::new(r), w, n: 0 };
        let server = tokio::spawn(async move {
            let mut asked = String::new();
            BufReader::new(&mut theirs).read_line(&mut asked).await.unwrap();
            let id = serde_json::from_str::<Value>(&asked).unwrap()["id"].clone();
            let answer = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": "upstream timed out after sending" } });
            theirs.write_all(format!("{answer}\n").as_bytes()).await.unwrap();
            theirs
        });
        let out = s.rpc(method, json!({})).await;
        let _theirs = server.await.unwrap();
        match out {
            Err(CallError::Unknown(m)) if unknown => assert!(m.contains("upstream timed out"), "{m}"),
            Err(CallError::NotSent(m)) if !unknown => assert!(m.contains("upstream timed out"), "{m}"),
            other => panic!("{method}: {:?}", other.err()),
        }
    }
}

/// A store is one label directly under its app's domain, however the
/// person names it; anything that would reach another host is not one.
#[test]
fn a_store_is_one_name_under_its_apps_domain() {
    let d = "myshopify.com";
    for (named, host) in [("acme", "acme.myshopify.com"), ("Acme-Coffee.myshopify.com", "acme-coffee.myshopify.com"), (" https://acme2.myshopify.com/ ", "acme2.myshopify.com")] {
        assert_eq!(store_host(d, named).as_deref(), Some(host), "{named}");
    }
    for named in [
        "",
        "a.b.myshopify.com",
        "acme.myshopify.com:8443",
        "acme.myshopify.com/admin",
        "evil.com",
        "acme.myshopify.com.evil.com",
        "-acme",
        "acme_x",
        "*.myshopify.com",
        "127.0.0.1",
        "acme@evil.com",
        &"a".repeat(64),
    ] {
        assert_eq!(store_host(d, named), None, "{named}");
    }
    assert!(store_domain_ok(d) && !store_domain_ok("com") && !store_domain_ok("*.myshopify.com") && !store_domain_ok("MyShopify.com"));
}

/// A per-store app's microVM reaches its manifest's hosts and the one
/// store the person's sign-in is for, checked again; with no store, or
/// a host that is not one, it reaches nothing and the call is not sent.
/// The proxy then refuses every other store.
#[test]
fn a_store_apps_microvm_reaches_only_its_store() {
    let c: Connector = toml::from_str(&format!(
        "name = \"shopify\"\ntransport = \"brokered\"\nurl = \"sha256:{}\"\naudience = \"private\"\nlabel = \"private+untrusted\"\nstore_domain = \"myshopify.com\"",
        "0a".repeat(32)
    ))
    .unwrap();
    let hosts = hosts_for(&c, Some("acme.myshopify.com")).unwrap();
    assert_eq!(hosts, ["acme.myshopify.com"]);
    assert!(admits(&hosts, "acme.myshopify.com:443"));
    for t in ["other.myshopify.com:443", "myshopify.com:443", "admin.shopify.com:443", "acme.myshopify.com:80"] {
        assert!(!admits(&hosts, t), "{t}");
    }
    for h in [None, Some("evil.com"), Some("a.b.myshopify.com"), Some("ACME.myshopify.com")] {
        assert!(hosts_for(&c, h).is_err(), "{h:?}");
    }
}

#[test]
fn the_proxy_admits_only_the_manifests_hosts_exactly() {
    let hosts = vec!["gmail.googleapis.com".to_string(), "127.0.0.1:8080".to_string()];
    assert!(admits(&hosts, "gmail.googleapis.com:443"));
    assert!(admits(&hosts, "GMAIL.googleapis.com:443"));
    assert!(admits(&hosts, "127.0.0.1:8080"));
    for t in ["gmail.googleapis.com:80", "googleapis.com:443", "evil.gmail.googleapis.com:443", "gmail.googleapis.com.evil:443", "127.0.0.1:8081", "127.0.0.1:443", ""] {
        assert!(!admits(&hosts, t), "{t}");
    }
}

/// What the egress proxy answers a microVM's CONNECT to `target`.
async fn proxy_answer(target: &str, hosts: &[&str], resolve: &[(&str, String)]) -> String {
    let (mut vm, host_side) = UnixStream::pair().unwrap();
    let hosts = hosts.iter().map(|h| h.to_string()).collect();
    let resolve = Arc::new(resolve.iter().map(|(k, v)| (k.to_string(), v.clone())).collect());
    let t = tokio::spawn(tunnel(host_side, hosts, "mail".into(), resolve));
    vm.write_all(format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n\r\n").as_bytes()).await.unwrap();
    let mut line = String::new();
    BufReader::new(&mut vm).read_line(&mut line).await.unwrap();
    drop(vm);
    t.await.unwrap();
    line
}

/// A manifest host whose name DNS points inside the server's network
/// (here `localhost`, or an address literal) is refused at the proxy,
/// even with a listener there; one the config pins to an internal
/// address (a stand-in, an operator's own server) is reached.
#[tokio::test(flavor = "current_thread")]
async fn the_proxy_refuses_a_private_address_unless_configured() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            drop(s);
        }
    });
    for target in [format!("localhost:{port}"), format!("127.0.0.1:{port}"), format!("[::1]:{port}"), format!("[::ffff:127.0.0.1]:{port}")] {
        let got = proxy_answer(&target, &[&target], &[]).await;
        assert!(got.starts_with("HTTP/1.1 502"), "{target}: {got}");
    }
    let target = format!("api.example:{port}");
    let got = proxy_answer(&target, &[&target], &[(&target, format!("127.0.0.1:{port}"))]).await;
    assert!(got.starts_with("HTTP/1.1 200"), "{got}");
    assert!(dial("api.example", &Default::default()).await.is_err(), "a target with no port");
}

#[test]
fn an_instance_has_no_network_device_and_no_disk() {
    let sb = Sandbox { firecracker: "/fc".into(), kernel_image: "/k".into(), rootfs: "/r".into(), jailer: None, vcpus: 1, memory_mib: 512, workspace_mib: 1 };
    let c = vm_config(&sb, &Cfg::default(), Path::new("/i.cpio"), Path::new("/v.sock"));
    assert!(c.get("network-interfaces").is_none());
    assert_eq!(c["drives"], json!([]));
    assert_eq!(c["boot-source"]["initrd_path"], "/i.cpio");
}

/// The images are the release's unless the config names others.
#[test]
fn a_release_brings_its_server_images() {
    let install = tempfile::tempdir().unwrap();
    assert_eq!(images(&Cfg::default(), Some(install.path())), None);
    std::fs::create_dir(install.path().join(IMAGES)).unwrap();
    assert_eq!(images(&Cfg::default(), Some(install.path())), Some(install.path().join(IMAGES)));
    let cfg = Cfg { images: Some("/elsewhere".into()), ..Cfg::default() };
    assert_eq!(images(&cfg, Some(install.path())), Some(PathBuf::from("/elsewhere")));
}

#[test]
fn an_image_is_named_by_its_full_digest() {
    assert!(digest(&format!("sha256:{}", "0a".repeat(32))).is_ok());
    for e in ["https://a.example/mcp", "sha256:abc", &format!("sha256:{}", "0A".repeat(32)), &format!("sha512:{}", "0a".repeat(32))] {
        assert!(digest(e).is_err(), "{e}");
    }
}

/// Erasing or halting a person stops every account of theirs, a named
/// slot's too: its waiting call's fence moves. A Disconnect of one slot
/// fences only that slot, not the person's primary.
#[tokio::test]
async fn a_persons_stop_covers_every_account_of_theirs() {
    let d = tempfile::tempdir().unwrap();
    let b = Brokered::new(None, Cfg::default(), d.path());
    let primary = AccountRef::primary("alice");
    let work = AccountRef::new(SignInOwner::Person("alice".into()), crate::connectors::AccountSlot::parse("work"));
    let bob = AccountRef::primary("bob");
    b.stop(Some("google"), Whose::Account(&work)).await;
    assert_eq!((b.generation("google", &primary), b.generation("google", &work)), (0, 1), "one slot's Disconnect fenced the primary");
    b.stop(None, Whose::Owner(&SignInOwner::Person("alice".into()))).await;
    assert_eq!((b.generation("google", &primary), b.generation("google", &work), b.generation("google", &bob)), (1, 2, 0));
    assert_eq!(b.generation("microsoft", &work), 1, "a person's stop covers every app");
}

#[tokio::test]
async fn connect_stream_and_tunnel_enforce_bounds_timeouts_and_strict_request_line() {
    // 1. connect_stream rejects oversized ack without trailing newline or > MAX_CONNECT_ACK_BYTES.
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let srv = tokio::spawn(async move {
        let mut buf = [0u8; 64];
        let _ = theirs.read(&mut buf).await;
        let _ = theirs.write_all(&vec![b'A'; (MAX_CONNECT_ACK_BYTES as usize) + 32]).await;
    });
    let err = match connect_stream(ours, Duration::from_secs(1)).await {
        Ok(_) => panic!("oversized ack unexpectedly accepted"),
        Err(e) => e,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::Other);
    srv.await.unwrap();

    // 2. connect_stream rejects OK without newline or times out on stalled peer.
    let (ours, _theirs) = UnixStream::pair().unwrap();
    let err = match connect_stream(ours, Duration::from_millis(50)).await {
        Ok(_) => panic!("stalled peer unexpectedly succeeded"),
        Err(e) => e,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);

    // 3. tunnel_with_timeout rejects malformed CONNECT request lines with 403 and drops stalled clients.
    for bad_req in [
        "CONNECT api.example:443 HTTP/1.1 EXTRA\r\nHost: api.example:443\r\n\r\n",
        "CONNECT api.example:443 HTTP/2.0\r\nHost: api.example:443\r\n\r\n",
        "CONNECT api.example:443\r\nHost: api.example:443\r\n\r\n",
    ] {
        let (mut vm, host_side) = UnixStream::pair().unwrap();
        let hosts = vec!["api.example".to_string()];
        let t = tokio::spawn(tunnel_with_timeout(host_side, hosts, "mail".into(), Arc::default(), Duration::from_secs(1)));
        vm.write_all(bad_req.as_bytes()).await.unwrap();
        let mut line = String::new();
        BufReader::new(&mut vm).read_line(&mut line).await.unwrap();
        assert!(line.starts_with("HTTP/1.1 403"), "{bad_req:?}: {line}");
        drop(vm);
        t.await.unwrap();
    }

    let (mut vm, host_side) = UnixStream::pair().unwrap();
    let t = tokio::spawn(tunnel_with_timeout(host_side, vec!["api.example".into()], "mail".into(), Arc::default(), Duration::from_millis(50)));
    t.await.unwrap();
    let mut b = [0u8; 8];
    assert_eq!(vm.read(&mut b).await.unwrap(), 0);
}

#[test]
fn busy_guard_decrements_even_when_dropped_early() {
    let dir = tempfile::tempdir().unwrap();
    let inst = Arc::new(Instance {
        hosts: vec![],
        dir: dir.path().join("inst"),
        vsock: dir.path().join("v.sock"),
        child: Mutex::new(None),
        proxy: None,
        used: Mutex::new(Instant::now()),
        busy: AtomicUsize::new(0),
    });
    {
        let _guard = BusyGuard::enter(inst.clone());
        assert_eq!(inst.busy.load(Ordering::SeqCst), 1);
    }
    assert_eq!(inst.busy.load(Ordering::SeqCst), 0);
}

#[test]
fn start_lock_shares_per_key_and_prunes_idle_entries_above_limit() {
    let d = tempfile::tempdir().unwrap();
    let b = Brokered::new(None, Cfg::default(), d.path());
    let k1 = (String::from("mail"), AccountRef::primary("alice"));
    let k2 = (String::from("mail"), AccountRef::primary("bob"));
    assert!(Arc::ptr_eq(&b.start_lock(&k1), &b.start_lock(&k1)));
    assert!(!Arc::ptr_eq(&b.start_lock(&k1), &b.start_lock(&k2)));

    let held_key = (String::from("mail"), AccountRef::primary("pinned"));
    let held_lock = b.start_lock(&held_key);
    for i in 0..MAX_BROKERED_START_LOCKS {
        let _ = b.start_lock(&(String::from("mail"), AccountRef::primary(&format!("u{i}"))));
    }
    let extra = b.start_lock(&(String::from("mail"), AccountRef::primary("overflow")));
    let map = b.starting.lock().unwrap();
    assert!(map.len() < MAX_BROKERED_START_LOCKS, "idle start locks were not pruned: {}", map.len());
    assert!(map.contains_key(&held_key), "in-use start lock was evicted");
    drop(held_lock);
    drop(extra);
}

#[tokio::test]
async fn stop_does_not_block_while_start_lock_held_and_bumps_generation() {
    let d = tempfile::tempdir().unwrap();
    let b = Arc::new(Brokered::new(None, Cfg::default(), d.path()));
    let acct = AccountRef::primary("alice");
    let gate = b.start_lock(&(String::from("mail"), acct.clone()));
    let _held = gate.lock().await;
    let stopped = tokio::time::timeout(Duration::from_secs(1), b.stop(Some("mail"), Whose::Everyone)).await.expect("stop blocked on per-key start lock");
    assert_eq!(stopped, 0);
    assert_eq!(b.generation("mail", &acct), 1);
}

#[tokio::test]
async fn proxy_rejects_with_503_when_connection_limit_is_reached() {
    let d = tempfile::tempdir().unwrap();
    let sock_path = d.path().join("p.sock");
    let listener = UnixListener::bind(&sock_path).unwrap();
    let task = tokio::spawn(proxy(listener, vec!["api.example".into()], "mail".into(), Arc::default()));

    let mut held = Vec::with_capacity(MAX_PROXY_CONNECTIONS);
    for _ in 0..MAX_PROXY_CONNECTIONS {
        held.push(UnixStream::connect(&sock_path).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(50)).await;

    let mut extra = UnixStream::connect(&sock_path).await.unwrap();
    let mut reply = String::new();
    let read = tokio::time::timeout(Duration::from_secs(2), async {
        tokio::io::AsyncReadExt::read_to_string(&mut extra, &mut reply).await.unwrap();
    })
    .await;
    assert!(read.is_ok(), "timed out waiting for 503 under proxy saturation");
    assert!(reply.starts_with("HTTP/1.1 503 Service Unavailable"), "unexpected reply: {reply:?}");

    drop(held);
    task.abort();
}
