//! Unified hybrid retrieval (Stage 4): single provider-agnostic `Embedder`,
//! partial `pgvector` HNSW indexes, Reciprocal Rank Fusion (RRF), RLS-walled
//! per-person semantic vectors and entity graphs, and semantic memory dedup.

pub mod embedder;
pub mod entities;
pub mod memory_store;
pub mod routes;
pub mod rrf;

#[cfg(test)]
mod stage4_tests;

pub use embedder::Embedding;
pub use routes::router;

use std::time::Duration;

/// RRF damping constant k (`score += weight / (k + rank)`).
pub const RRF_K: f64 = 60.0;
/// Weight given to dense vector similarity candidates in RRF.
pub const RRF_VECTOR_WEIGHT: f64 = 1.0;
/// Weight given to lexical BM25 / full-text candidates in RRF.
pub const RRF_LEXICAL_WEIGHT: f64 = 1.0;
/// Weight given to 1-hop entity-graph expansion candidates in RRF.
pub const RRF_GRAPH_WEIGHT: f64 = 0.65;

/// Maximum input characters forwarded to an embedding endpoint per item.
pub const MAX_EMBED_INPUT_CHARS: usize = 8_000;
/// Maximum items sent in one embeddings HTTP batch call.
pub const MAX_EMBED_BATCH_ITEMS: usize = 32;
/// Maximum JSON response bytes read from an embeddings endpoint.
pub const MAX_EMBED_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Connection timeout waiting on the configured embeddings server.
pub const EMBED_CONNECT_WAIT_SECS: Duration = Duration::from_secs(10);

/// Minimum cosine similarity required to treat a new fact as a semantic
/// paraphrase of an existing fact (when negation polarity matches).
pub const SEMANTIC_DEDUP_COSINE_THRESHOLD: f32 = 0.90;
/// Minimum alphanumeric word count before semantic dedup triggers.
pub const SEMANTIC_DEDUP_MIN_WORDS: usize = 4;
/// Maximum cosine distance (`1 - cosine_similarity`) accepted from vector search
/// (`<= 0.75` keeps only similarity `>= 0.25`).
pub const MAX_VECTOR_COSINE_DISTANCE: f64 = 0.75;
/// Candidate depth requested from each vector/lexical retrieval channel prior to RRF.
pub const MAX_HNSW_CANDIDATES: i64 = 40;
/// Dynamic candidate list size configured per RLS transaction via `hnsw.ef_search`.
pub const HNSW_EF_SEARCH: i32 = 64;
/// Maximum graph-expanded memory hits fetched per search query.
pub const MAX_GRAPH_NEIGHBORS: i64 = 12;

/// Cap on entities extracted from a single memory fact.
pub const MAX_ENTITIES_PER_FACT: usize = 16;
/// Cap on relation edges extracted from a single memory fact.
pub const MAX_LINKS_PER_FACT: usize = 24;
/// Maximum character length kept for a normalized entity name.
pub const ENTITY_NAME_MAX_CHARS: usize = 96;

/// Common embedding dimensions provisioned with partial functional HNSW cosine indexes.
pub const KNOWN_HNSW_DIMS: [u32; 5] = [384, 768, 1024, 1536, 3072];
/// Maximum dimensions supported by pgvector float32 `vector` HNSW indexes; larger
/// dimensions (such as `3072`) automatically index as `halfvec`.
pub const MAX_HNSW_FLOAT32_DIM: u32 = 2_000;

/// Idempotent schema migration for per-person vector embeddings and entity graphs.
pub fn migrate_sql(role: &str) -> String {
    let reader = format!("{role}_person");
    let mut hnsw_indexes = String::new();
    for dim in KNOWN_HNSW_DIMS {
        let cast = rrf::hnsw_cast(dim);
        let ops = rrf::hnsw_ops(dim);
        hnsw_indexes.push_str(&format!(
            "CREATE INDEX IF NOT EXISTS content_embeddings_hnsw_{dim}
             ON public.content_embeddings USING hnsw ((embedding::{cast}) {ops})
             WHERE dim = {dim};\n"
        ));
    }
    format!(
        "CREATE EXTENSION IF NOT EXISTS vector;
         CREATE EXTENSION IF NOT EXISTS pg_trgm;
         DO $$ BEGIN CREATE ROLE {reader} NOLOGIN; EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; END $$;
         DO $$ BEGIN IF NOT pg_has_role('{role}', '{reader}', 'MEMBER') THEN GRANT {reader} TO {role}; END IF; END $$;
         GRANT USAGE ON SCHEMA public TO {reader};

         CREATE TABLE IF NOT EXISTS public.content_embeddings (
             seq        bigint PRIMARY KEY REFERENCES public.content (seq) ON DELETE CASCADE,
             person     text NOT NULL,
             model      text NOT NULL,
             dim        integer NOT NULL,
             embedding  vector NOT NULL,
             updated_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE INDEX IF NOT EXISTS content_embeddings_person_model ON public.content_embeddings (person, model);
         {hnsw_indexes}
         ALTER TABLE public.content_embeddings ENABLE ROW LEVEL SECURITY;
         ALTER TABLE public.content_embeddings FORCE ROW LEVEL SECURITY;
         REVOKE ALL ON public.content_embeddings FROM PUBLIC;
         GRANT SELECT, INSERT, UPDATE, DELETE ON public.content_embeddings TO {role};
         GRANT SELECT ON public.content_embeddings TO {reader};
         DROP POLICY IF EXISTS content_embeddings_kernel ON public.content_embeddings;
         CREATE POLICY content_embeddings_kernel ON public.content_embeddings FOR ALL TO {role} USING (true) WITH CHECK (true);
         DROP POLICY IF EXISTS content_embeddings_person ON public.content_embeddings;
         CREATE POLICY content_embeddings_person ON public.content_embeddings FOR SELECT TO {reader}
             USING (person = NULLIF(current_setting('magnus.person', true), ''));

         CREATE TABLE IF NOT EXISTS public.entities (
             id         text PRIMARY KEY,
             person     text NOT NULL,
             kind       text NOT NULL,
             name       text NOT NULL,
             norm_name  text NOT NULL,
             updated_at timestamptz NOT NULL DEFAULT now()
         );
         CREATE UNIQUE INDEX IF NOT EXISTS entities_person_kind_norm ON public.entities (person, kind, norm_name);
         CREATE INDEX IF NOT EXISTS entities_person_norm_trgm ON public.entities USING gin (norm_name gin_trgm_ops);
         ALTER TABLE public.entities ENABLE ROW LEVEL SECURITY;
         ALTER TABLE public.entities FORCE ROW LEVEL SECURITY;
         REVOKE ALL ON public.entities FROM PUBLIC;
         GRANT SELECT, INSERT, UPDATE, DELETE ON public.entities TO {role};
         GRANT SELECT ON public.entities TO {reader};
         DROP POLICY IF EXISTS entities_kernel ON public.entities;
         CREATE POLICY entities_kernel ON public.entities FOR ALL TO {role} USING (true) WITH CHECK (true);
         DROP POLICY IF EXISTS entities_person ON public.entities;
         CREATE POLICY entities_person ON public.entities FOR SELECT TO {reader}
             USING (person = NULLIF(current_setting('magnus.person', true), ''));

         CREATE TABLE IF NOT EXISTS public.entity_mentions (
             entity_id       text NOT NULL REFERENCES public.entities (id) ON DELETE CASCADE,
             person          text NOT NULL,
             source_seq      bigint NOT NULL REFERENCES public.content (seq) ON DELETE CASCADE,
             memory_id       text NOT NULL,
             label_untrusted boolean NOT NULL DEFAULT false,
             label_private   boolean NOT NULL DEFAULT false,
             created_at      timestamptz NOT NULL DEFAULT now(),
             PRIMARY KEY (entity_id, source_seq)
         );
         CREATE INDEX IF NOT EXISTS entity_mentions_person_seq ON public.entity_mentions (person, source_seq);
         CREATE INDEX IF NOT EXISTS entity_mentions_person_ent ON public.entity_mentions (person, entity_id);
         ALTER TABLE public.entity_mentions ENABLE ROW LEVEL SECURITY;
         ALTER TABLE public.entity_mentions FORCE ROW LEVEL SECURITY;
         REVOKE ALL ON public.entity_mentions FROM PUBLIC;
         GRANT SELECT, INSERT, UPDATE, DELETE ON public.entity_mentions TO {role};
         GRANT SELECT ON public.entity_mentions TO {reader};
         DROP POLICY IF EXISTS entity_mentions_kernel ON public.entity_mentions;
         CREATE POLICY entity_mentions_kernel ON public.entity_mentions FOR ALL TO {role} USING (true) WITH CHECK (true);
         DROP POLICY IF EXISTS entity_mentions_person ON public.entity_mentions;
         CREATE POLICY entity_mentions_person ON public.entity_mentions FOR SELECT TO {reader}
             USING (person = NULLIF(current_setting('magnus.person', true), ''));

         CREATE TABLE IF NOT EXISTS public.entity_links (
             person          text NOT NULL,
             src_id          text NOT NULL REFERENCES public.entities (id) ON DELETE CASCADE,
             rel             text NOT NULL,
             dst_id          text NOT NULL REFERENCES public.entities (id) ON DELETE CASCADE,
             source_seq      bigint NOT NULL REFERENCES public.content (seq) ON DELETE CASCADE,
             memory_id       text NOT NULL,
             label_untrusted boolean NOT NULL DEFAULT false,
             label_private   boolean NOT NULL DEFAULT false,
             created_at      timestamptz NOT NULL DEFAULT now(),
             PRIMARY KEY (person, src_id, rel, dst_id, source_seq)
         );
         CREATE INDEX IF NOT EXISTS entity_links_person_src ON public.entity_links (person, src_id);
         CREATE INDEX IF NOT EXISTS entity_links_person_dst ON public.entity_links (person, dst_id);
         CREATE INDEX IF NOT EXISTS entity_links_seq ON public.entity_links (source_seq);
         ALTER TABLE public.entity_links ENABLE ROW LEVEL SECURITY;
         ALTER TABLE public.entity_links FORCE ROW LEVEL SECURITY;
         REVOKE ALL ON public.entity_links FROM PUBLIC;
         GRANT SELECT, INSERT, UPDATE, DELETE ON public.entity_links TO {role};
         GRANT SELECT ON public.entity_links TO {reader};
         DROP POLICY IF EXISTS entity_links_kernel ON public.entity_links;
         CREATE POLICY entity_links_kernel ON public.entity_links FOR ALL TO {role} USING (true) WITH CHECK (true);
         DROP POLICY IF EXISTS entity_links_person ON public.entity_links;
         CREATE POLICY entity_links_person ON public.entity_links FOR SELECT TO {reader}
             USING (person = NULLIF(current_setting('magnus.person', true), ''));"
    )
}
