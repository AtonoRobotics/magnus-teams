//! Stage 4 tests: RRF fusion, entity extraction, OpenAI/Gemini embedder,
//! HNSW + iterative_scan + RLS knowledge search, hybrid memory search with
//! 1-hop entity graph, semantic dedup + negation guard, and GDPR erasure.

use super::entities::extract_fact_entities;
use super::migrate_sql;
use super::rrf::{fuse, known_hnsw_dim, RrfChannel};
use crate::admin_app::tests::server_with;
use crate::config::Config;
use crate::events::Ev;
use crate::knowledge::migrate_sql as knowledge_migrate_sql;
use crate::legal::TEST_CONFIG as LEGAL;
use crate::memory_index::{Filed, Filing, Teller};
use crate::spend::allowance::Owner;
use axum::http::HeaderMap;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};

fn unit_vec_384(dims: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; 384];
    for &(idx, val) in dims {
        v[idx] = val;
    }
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

#[test]
fn rrf_fuse_combines_channels_deduplicates_and_breaks_ties_deterministically() {
    let lex = RrfChannel { weight: 1.0, ranked: vec!["a", "b", "c", "a"] };
    let vec_ch = RrfChannel { weight: 1.0, ranked: vec!["c", "b", "d"] };
    let graph = RrfChannel { weight: 0.65, ranked: vec!["e", "b"] };
    let fused = fuse(&[lex, vec_ch, graph], 60.0, 4);
    assert_eq!(fused.iter().map(|h| h.key).collect::<Vec<_>>(), vec!["b", "c", "a", "d"]);
    assert_eq!(known_hnsw_dim(384), Some(384));
    assert_eq!(known_hnsw_dim(512), None);
}

#[test]
fn entity_extractor_handles_emails_relations_acronyms_and_topics() {
    let g = extract_fact_entities("mo", "Sarah Chen leads Project Apollo in Q4 and emails sarah@acme.com.", Some("Engineering"));
    let norms: Vec<(&str, &str)> = g.entities.iter().map(|e| (e.kind.as_str(), e.norm_name.as_str())).collect();
    assert!(norms.contains(&("entity", "sarah chen")), "{norms:?}");
    assert!(norms.contains(&("entity", "project apollo")), "{norms:?}");
    assert!(norms.contains(&("acronym", "q4")), "{norms:?}");
    assert!(norms.contains(&("email", "sarah@acme.com")), "{norms:?}");
    assert!(norms.contains(&("domain", "acme.com")), "{norms:?}");
    assert!(norms.contains(&("topic", "engineering")), "{norms:?}");

    let rels: Vec<&str> = g.links.iter().map(|l| l.rel.as_str()).collect();
    assert!(rels.contains(&"leads"), "{rels:?}");
    assert!(rels.contains(&"belongs_to_domain"), "{rels:?}");
    assert!(rels.contains(&"in_topic"), "{rels:?}");
}

#[test]
fn embeddings_config_validates_ssrf_provider_and_dimensions() {
    let check_toml = |emb_block: &str| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("magnus.toml");
        std::fs::write(
            &path,
            format!(
                "[server]\nstate_dir = {:?}\nlisten = \"127.0.0.1:0\"\n[database]\nurl = \"postgres://x\"\n[model]\nname = \"m\"\nadapter = \"a\"\nmax_tokens = 1\n{LEGAL}{emb_block}",
                dir.path().join("state")
            ),
        )
        .unwrap();
        Config::load(&path)
    };

    assert!(check_toml("[knowledge.embeddings]\nurl = \"http://169.254.169.254/latest\"\nmodel = \"e\"\n").is_err(), "IMDS must be blocked");
    assert!(check_toml("[knowledge.embeddings]\nurl = \"http://127.0.0.1:11434/v1\"\nmodel = \"e\"\nprovider = \"bogus\"\n").is_err());
    assert!(check_toml("[knowledge.embeddings]\nurl = \"http://127.0.0.1:11434/v1\"\nmodel = \"e\"\ndimensions = 99999\n").is_err());
    let ok = check_toml("[knowledge.embeddings]\nurl = \"http://127.0.0.1:11434/v1\"\nmodel = \"text-embedding-004\"\nprovider = \"gemini\"\ndimensions = 768\n").unwrap();
    assert_eq!(ok.knowledge.embeddings.as_ref().and_then(|e| e.dimensions), Some(768));
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_and_gemini_embedders_parse_bill_and_preserve_literal_format() {
    // OpenAI single + batch
    let openai = Router::new().route(
        "/v1/embeddings",
        post(|Json(body): Json<Value>| async move {
            let inputs = body["input"].as_array().cloned().unwrap_or_default();
            let data: Vec<Value> = inputs.iter().enumerate().map(|(i, _)| json!({ "index": i, "embedding": [0.5 + (i as f64) * 0.1, 0.25] })).collect();
            Json(json!({ "data": data, "usage": { "prompt_tokens": inputs.len() * 4 } }))
        }),
    );
    let l1 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let u1 = format!("http://{}/v1", l1.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(l1, openai).await;
    });
    let s1 = server_with(&format!("[knowledge.embeddings]\nurl = {u1:?}\nmodel = \"text-embedding-3-small\"\nusd_per_mtok = 0.0\n"), |_| Router::new()).await;
    let lit = s1.k.embed(Owner::Person("mo".into()), "hello").await.unwrap();
    assert_eq!(lit, Some(("text-embedding-3-small".to_string(), "[0.5,0.25]".to_string())));
    let batch = s1.k.embed_batch(Owner::Person("mo".into()), &["one", "two"]).await.unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].as_ref().unwrap().values, vec![0.5, 0.25]);
    s1.done().await;

    // Gemini single + batch with x-goog-api-key header
    let gemini = Router::new()
        .route(
            "/v1beta/models/text-embedding-004:embedContent",
            post(|headers: HeaderMap, Json(_): Json<Value>| async move {
                assert_eq!(headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()), Some("gem-key-123"));
                Json(json!({ "embedding": { "values": [0.25, 0.75] } }))
            }),
        )
        .route(
            "/v1beta/models/text-embedding-004:batchEmbedContents",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()), Some("gem-key-123"));
                let n = body["requests"].as_array().map(Vec::len).unwrap_or(0);
                let embs: Vec<Value> = (0..n).map(|i| json!({ "values": [0.1 + (i as f64) * 0.2, 0.9] })).collect();
                Json(json!({ "embeddings": embs }))
            }),
        );
    let l2 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let u2 = format!("http://{}/v1beta", l2.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(l2, gemini).await;
    });
    let s2 = server_with(
        &format!("[knowledge.embeddings]\nurl = {u2:?}\nmodel = \"text-embedding-004\"\nprovider = \"gemini\"\ncredential = \"gem_embed\"\nusd_per_mtok = 0.0\n"),
        |_| Router::new(),
    )
    .await;
    s2.k.vault.put("gem_embed", "gem-key-123").unwrap();
    let one = s2.k.embed_vec(Owner::Server, "hello").await.unwrap().unwrap();
    assert_eq!(one.values, vec![0.25, 0.75]);
    let many = s2.k.embed_batch(Owner::Server, &["alpha", "beta"]).await.unwrap();
    assert_eq!(many.len(), 2);
    assert_eq!(many[1].as_ref().unwrap().values, vec![0.3, 0.9]);
    s2.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn knowledge_hybrid_search_uses_hnsw_iterative_scan_rls_and_rrf() {
    let emb_app = Router::new().route(
        "/v1/embeddings",
        post(|Json(body): Json<Value>| async move {
            let txt = body["input"][0].as_str().unwrap_or_default().to_ascii_lowercase();
            let v = if txt.contains("executive salary") {
                unit_vec_384(&[(0, 1.0), (1, 0.01)])
            } else if txt.contains("airfare") || txt.contains("expense flight policy") {
                unit_vec_384(&[(0, 0.8), (1, 0.6)])
            } else {
                unit_vec_384(&[(2, 1.0)])
            };
            Json(json!({ "data": [{ "index": 0, "embedding": v }], "usage": { "prompt_tokens": 8 } }))
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let u = format!("http://{}/v1", l.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(l, emb_app).await;
    });

    let s = server_with(&format!("[knowledge.embeddings]\nurl = {u:?}\nmodel = \"mock-384\"\ndimensions = 384\nusd_per_mtok = 0.0\n"), |_| Router::new()).await;
    let db = s.store().await;
    db.batch_execute(&knowledge_migrate_sql("postgres")).await.unwrap();
    db.batch_execute(&migrate_sql("postgres")).await.unwrap();

    let idxs: Vec<String> = db.query("SELECT indexname FROM pg_indexes WHERE tablename = 'knowledge'", &[]).await.unwrap().into_iter().map(|r| r.get(0)).collect();
    assert!(idxs.iter().any(|n| n == "knowledge_hnsw_384"), "missing partial HNSW index: {idxs:?}");
    assert!(idxs.iter().any(|n| n == "knowledge_words_gin"), "missing GIN words index: {idxs:?}");

    for (id, title, text, readers) in [
        ("kb_fin1", "Exec Comp 1", "Executive salary bands for executives", json!([["group:finance"]])),
        ("kb_fin2", "Exec Comp 2", "Executive salary bonus schedule", json!([["group:finance"]])),
        ("kb_travel", "Travel Reimbursement", "Book economy airfare 14 days ahead for corporate trips", json!([["person:mo"]])),
        ("kb_code", "Invoice Tag KB-99", "Code KB-99 governs vendor receipts", json!([["person:mo"]])),
    ] {
        s.k.emit(
            "person:mo",
            Ev::KnowledgeAdded {
                id: id.into(),
                title: title.into(),
                text: text.into(),
                readers: serde_json::from_value(readers).unwrap(),
                integrity: "company".into(),
                source: Value::Null,
                author: "person:sam".into(),
                run: None,
                verification: None,
                value: None,
            },
        )
        .await
        .unwrap();
    }

    let mo = s.k.person("mo").unwrap();
    let hits = s.k.knowledge_for(&mo, "expense flight policy").await.unwrap();
    let ids: Vec<&str> = hits.iter().filter_map(|v| v["id"].as_str()).collect();
    assert!(ids.contains(&"kb_travel"), "expected semantic HNSW hit despite closer restricted finance entries: {ids:?}");
    assert!(!ids.contains(&"kb_fin1") && !ids.contains(&"kb_fin2"), "RLS leaked group:finance entries to mo: {ids:?}");

    let lex_hits = s.k.knowledge_for(&mo, "KB-99").await.unwrap();
    let lex_ids: Vec<&str> = lex_hits.iter().filter_map(|v| v["id"].as_str()).collect();
    assert!(lex_ids.contains(&"kb_code"), "expected exact lexical hit via RRF: {lex_ids:?}");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_hybrid_search_entity_graph_rls_dedup_taint_and_erasure() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    let emb_calls = Arc::new(AtomicUsize::new(0));
    let emb_calls_srv = emb_calls.clone();
    let emb_app = Router::new().route(
        "/v1/embeddings",
        post(move |Json(body): Json<Value>| {
            let emb_calls_srv = emb_calls_srv.clone();
            async move {
                emb_calls_srv.fetch_add(1, Ordering::SeqCst);
                let txt = body["input"][0].as_str().unwrap_or_default().to_ascii_lowercase();
                let v = if txt.contains("summary") || txt.contains("summaries") || txt.contains("digest") {
                    unit_vec_384(&[(0, 0.99), (1, 0.14)])
                } else if txt.contains("deploys") || txt.contains("tuesday") {
                    unit_vec_384(&[(5, 1.0)])
                } else if txt.contains("sarah") || txt.contains("apollo") {
                    unit_vec_384(&[(2, 0.9), (3, 0.4)])
                } else {
                    unit_vec_384(&[(4, 1.0)])
                };
                Json(json!({ "data": [{ "index": 0, "embedding": v }], "usage": { "prompt_tokens": 8 } }))
            }
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let u = format!("http://{}/v1", l.local_addr().unwrap());
    tokio::spawn(async move {
        let _ = axum::serve(l, emb_app).await;
    });

    let s = server_with(&format!("[knowledge.embeddings]\nurl = {u:?}\nmodel = \"mock-384\"\ndimensions = 384\nusd_per_mtok = 0.0\n"), |_| Router::new()).await;
    s.store().await.batch_execute(&migrate_sql("postgres")).await.unwrap();

    // Seed clean fact 1 & untrusted fact 2 for Mo, plus Ana's private fact 3
    let f1 = s.k.file_fact(Filing { person: "mo", fact: "Sarah Chen leads Project Apollo.", topic: Some("Projects"), teller: Teller::Person, answers_topic: false }).await.unwrap();
    let Filed::New(f1_id) = f1 else { panic!("expected Filed::New for f1") };
    assert_eq!(emb_calls.load(Ordering::SeqCst), 1, "file_fact must reuse pending_emb without double-charging embeddings");

    let mut untrusted_run = {
        let r_id = crate::tools_core::tests::idle_run(&s).await;
        s.k.read(|st| st.runs.get(&r_id).unwrap().clone())
    };
    untrusted_run.untrusted = true;
    let f2 =
        s.k.file_fact(Filing {
            person: "mo",
            fact: "Project Apollo deploys every Tuesday at 09:00 UTC.",
            topic: None,
            teller: Teller::Run { run: &untrusted_run, pass: false },
            answers_topic: false,
        })
        .await
        .unwrap();
    let Filed::New(f2_id) = f2 else { panic!("expected Filed::New for f2") };

    let ana_f =
        s.k.file_fact(Filing { person: "ana", fact: "Sarah Chen leads Project Apollo secret acquisition.", topic: None, teller: Teller::Person, answers_topic: false })
            .await
            .unwrap();
    assert!(matches!(ana_f, Filed::New(_)));

    // Semantic deduplication + negation polarity guard
    let pref1 =
        s.k.file_fact(Filing { person: "mo", fact: "Mo prefers concise status summaries on Fridays.", topic: None, teller: Teller::Person, answers_topic: false }).await.unwrap();
    let Filed::New(pref1_id) = pref1 else { panic!("expected Filed::New for pref1") };

    let paraphrase =
        s.k.file_fact(Filing { person: "mo", fact: "Mo likes brief progress digests on Friday.", topic: None, teller: Teller::Person, answers_topic: false }).await.unwrap();
    assert_eq!(paraphrase, Filed::Known(pref1_id), "semantic paraphrase must dedup to existing fact");

    let negation_flip =
        s.k.file_fact(Filing { person: "mo", fact: "Mo never wants concise status summaries on Fridays.", topic: None, teller: Teller::Person, answers_topic: false })
            .await
            .unwrap();
    assert!(matches!(negation_flip, Filed::New(_)), "negation flip must NOT dedup even at similarity > 0.90");

    // 1-hop entity graph query for "Sarah Chen" pulls BOTH f1 and untrusted f2 (via Project Apollo), preserving untrusted taint & blocking Ana
    let run_mo = crate::tools_core::tests::idle_run(&s).await;
    let hits = s.k.memory_hits(&run_mo, "Sarah Chen deployment").await.unwrap();
    let hit_ids: Vec<&str> = hits.iter().map(|m| m.entry.id.as_str()).collect();
    assert!(hit_ids.contains(&f1_id.as_str()), "missing direct entity hit: {hit_ids:?}");
    assert!(hit_ids.contains(&f2_id.as_str()), "missing 1-hop graph expansion hit: {hit_ids:?}");
    assert!(hits.iter().all(|m| m.entry.person == "mo"), "cross-person memory leak!");
    assert!(hits.iter().any(|m| m.entry.id == f2_id && m.entry.label.untrusted), "graph-expanded untrusted fact must keep its taint label");

    // HTTP endpoints: /v1/memory/search and /v1/memory/graph obey caller isolation
    let mo_tok = s.token("mo").await;
    let (st_s, res_s) = s.get(&mo_tok, "/v1/memory/search?q=Sarah%20Chen").await;
    assert_eq!(st_s, 200);
    let search_ids: Vec<&str> = res_s["memory"].as_array().unwrap().iter().filter_map(|v| v["id"].as_str()).collect();
    assert!(search_ids.contains(&f1_id.as_str()) && search_ids.contains(&f2_id.as_str()), "{res_s}");

    let (st_g, res_g) = s.get(&mo_tok, "/v1/memory/graph").await;
    assert_eq!(st_g, 200);
    assert!(res_g["entities"].as_array().unwrap().iter().any(|e| e["norm_name"] == "sarah chen"));
    assert!(res_g["links"].as_array().unwrap().iter().any(|l| l["rel"] == "leads"));
    assert!(!res_g.to_string().contains("secret acquisition"), "graph endpoint leaked another person's fact");

    // Direct Postgres RLS wall test as postgres_person
    {
        let mut db = s.store().await;
        let tx = db.transaction().await.unwrap();
        tx.execute("SELECT set_config('role', 'postgres_person', true), set_config('magnus.person', 'mo', true)", &[]).await.unwrap();
        let leaked_vecs: i64 = tx.query_one("SELECT count(*) FROM public.content_embeddings WHERE person <> 'mo'", &[]).await.unwrap().get(0);
        let leaked_ents: i64 = tx.query_one("SELECT count(*) FROM public.entities WHERE person <> 'mo'", &[]).await.unwrap().get(0);
        assert_eq!((leaked_vecs, leaked_ents), (0, 0), "RLS allowed cross-person rows");
        tx.rollback().await.unwrap();
    }

    // Trash hides f2 from search & graph; Restore brings it back
    s.k.emit("kernel", Ev::Completed { run: untrusted_run.id.clone(), summary: "done".into(), view: None, spoken: None }).await.unwrap();
    assert_eq!(s.k.trash("mo", false, &f2_id).await.unwrap(), Ok(()));
    let after_trash = s.k.memory_hits(&run_mo, "Tuesday deploys").await.unwrap();
    assert!(!after_trash.iter().any(|m| m.entry.id == f2_id), "trashed memory still appeared in hybrid search");
    assert!(s.k.restore("mo", &f2_id).await.unwrap());
    let after_restore = s.k.memory_hits(&run_mo, "Sarah Chen").await.unwrap();
    assert!(after_restore.iter().any(|m| m.entry.id == f2_id), "restored memory missing from hybrid search");

    // GDPR erasure removes all of Mo's embeddings & entity graph rows while preserving Ana's
    s.k.erase_person("person:sam", "mo").await.unwrap();
    let db = s.store().await;
    let mo_vecs: i64 = db.query_one("SELECT count(*) FROM public.content_embeddings WHERE person = 'mo'", &[]).await.unwrap().get(0);
    let mo_ents: i64 = db.query_one("SELECT count(*) FROM public.entities WHERE person = 'mo'", &[]).await.unwrap().get(0);
    let mo_links: i64 = db.query_one("SELECT count(*) FROM public.entity_links WHERE person = 'mo'", &[]).await.unwrap().get(0);
    let ana_ents: i64 = db.query_one("SELECT count(*) FROM public.entities WHERE person = 'ana'", &[]).await.unwrap().get(0);
    assert_eq!((mo_vecs, mo_ents, mo_links), (0, 0, 0), "erasure left mo retrieval rows behind");
    assert!(ana_ents > 0, "erasing mo deleted ana's entity graph");

    s.done().await;
}
