# Stage 4: Unified Embedder, pgvector HNSW + BM25 RRF Hybrid Search, RLS-Walled Entity Graph, and Semantic Memory Dedup

Date: 2026-12-11

## Decisions

1. **Unified provider-agnostic `Embedder` & startup URL validation (`crates/magnus/src/retrieval/embedder.rs`, `config.rs`, `config/load.rs`):**
   - Extended `config::Embeddings` with optional `provider` (`"openai"` default covering OpenAI, Ollama, llama.cpp, TEI, vLLM; `"gemini"` for Google `:embedContent` / `:batchEmbedContents`) and `dimensions` (`1..=4096`), preserving backward compatibility for legacy `[memory]` config sections.
   - Startup `Config::load` validates `[knowledge.embeddings]` URLs with `url_guard::validate_provider_url(..., cfg.web.allow_private_networks, true)` so local loopback endpoints (`127.0.0.1`) work out of the box while IMDS (`169.254.169.254`), non-HTTP schemes, and private LAN SSRF targets remain blocked.
   - `Kernel::embed_vec` and `Kernel::embed_batch` route through `spend::paid::Kernel::pay` with bounded JSON reads (`MAX_EMBED_RESPONSE_BYTES = 4 MiB`, `MAX_EMBED_INPUT_CHARS = 8_000`, `MAX_EMBED_BATCH_ITEMS = 32`), and `Recall::pending_emb` reuses semantic-dedup embeddings across `file_fact` -> `follow_retrieval` so facts are never double-billed.

2. **Partial functional `pgvector` HNSW indexes with `halfvec` >2000-dim support (`retrieval/mod.rs`, `retrieval/rrf.rs`, `knowledge.rs`, `knowledge_index.rs`):**
   - Provisioned partial functional HNSW cosine indexes for `KNOWN_HNSW_DIMS = [384, 768, 1024, 1536, 3072]` on both `public.knowledge` and `public.content_embeddings`, automatically mapping `<= 2000` dims to `vector(d) vector_cosine_ops` and `> 2000` dims (`3072`) to `halfvec(d) halfvec_cosine_ops` via `rrf::hnsw_cast` / `rrf::hnsw_ops` per pgvector's 2000-dim float32 HNSW limit.
   - Query transactions set `hnsw.iterative_scan = 'strict_order'` and `hnsw.ef_search = 64` so Postgres row-level security (`{role}_reader` / `{role}_person`) never suffers candidate starvation on filtered multi-tenant data.

3. **Reciprocal Rank Fusion (RRF) & RLS-walled per-person entity graph (`retrieval/rrf.rs`, `entities.rs`, `memory_store.rs`, `routes.rs`, `knowledge_index.rs`, `boundary/call.rs`):**
   - Deterministic `rrf::fuse` (`RRF_K = 60.0`) merges GIN full-text (`ts_rank_cd`) and HNSW cosine channels (`MAX_VECTOR_COSINE_DISTANCE = 0.75`) for `knowledge_search`, and merges lexical, HNSW vector, and 1-hop entity-graph expansion channels (`RRF_GRAPH_WEIGHT = 0.65`) for `memory_hits` / `GET /v1/memory/search`.
   - Added `public.content_embeddings`, `public.entities`, `public.entity_mentions`, and `public.entity_links` (`pg_trgm` trigram index + `FORCE ROW LEVEL SECURITY` scoped by `{role}_person` + `magnus.person`), plus `GET /v1/memory/graph`, `ON DELETE CASCADE` on `public.content`, hard deletion in `Kernel::erase_person`, and orphan pruning in `Log::finish_removals`.
   - Read paths filter strictly by live `current_memory` seqs so trashed/archived/superseded items remain excluded while preserving taint labels on graph-expanded facts.

4. **Semantic memory deduplication with shared polarity guard (`crates/magnus/src/memory_index.rs`):**
   - Extracted `negation_count` so both lexical (`same_fact`) and HNSW nearest-neighbor dedup (`SEMANTIC_DEDUP_COSINE_THRESHOLD = 0.90`, `SEMANTIC_DEDUP_MIN_WORDS = 4`) deduplicate paraphrases into existing clean memories while never collapsing negation-flipped corrections.

## Verification Summary
- `cargo test --locked -p magnus --lib -- retrieval:: knowledge_index:: recall:: memory_index:: an_embedding_is_priced_and_recorded`: `26 passed; 0 failed` (covering RRF fusion, entity/relation extraction, SSRF/provider config validation, OpenAI & Gemini embedders + billing, HNSW `iterative_scan` + RLS knowledge search, 1-hop entity graph + HTTP endpoints + RLS isolation + single-embed reuse + taint propagation, semantic dedup + negation guard, trash/restore, and GDPR erasure cascade).
- Full `magnus` `--lib` suite: `1,629 passed`, `1 ignored`, plus isolated re-run of `shared::coedit::records::tests::many_records_merge_in_linear_time` passed (`4.20s`); `--workspace --exclude magnus --lib --bins`: all crates passed (`0` failures).
- `cargo check --locked --tests --workspace`: passed with 0 warnings; `ci/ratchet.sh clippy`: `2` warnings (at `ci/clippy-baseline`).
- `ci/ratchet.sh size`, `retired` (`261`, 0 regressions), `tokens` (`always_tools_bytes: 38945`, `chat_prompt_bytes: 5946 <= 6008`, `agent_prompt_bytes: 4434`), `ci/no-scripts.sh`, `ci/*-check.sh`, `desktop/tests/*-check.mjs`, `cargo fmt --all --check`: all passed; `tests/invariants`, `.claude`, and `Cargo.lock` untouched.
