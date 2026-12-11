//! RLS-walled per-person embedding vector & entity graph store and indexer.

use super::embedder::Embedding;
use super::entities::{extract_fact_entities, normalize_entity_name, query_entity_terms};
use super::rrf::{is_undefined_table, known_hnsw_dim};
use super::{HNSW_EF_SEARCH, MAX_VECTOR_COSINE_DISTANCE};
use crate::events::{Ev, MemoryPayload};
use crate::kernel::Kernel;
use crate::log::Event;
use crate::recall::Recall;
use crate::spend::allowance::Owner;
use crate::tools::Label;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashSet;

fn is_missing_pg_config(err: &anyhow::Error) -> bool {
    err.chain().filter_map(|c| c.downcast_ref::<tokio_postgres::Error>()).any(|pg| pg.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_OBJECT))
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

async fn set_hnsw_params(tx: &tokio_postgres::Transaction<'_>) -> Result<bool> {
    if let Err(e) = tx.execute("SELECT set_config('hnsw.iterative_scan', 'strict_order', true), set_config('hnsw.ef_search', $1, true)", &[&HNSW_EF_SEARCH.to_string()]).await {
        let err = anyhow::Error::from(e);
        if is_missing_pg_config(&err) {
            return Ok(false);
        }
        return Err(err);
    }
    Ok(true)
}

impl Recall {
    /// Return true when an embedding for `(seq, model)` is already stored.
    pub(crate) async fn has_memory_embedding(&self, seq: i64, model: &str) -> Result<bool> {
        let c = self.pool().get().await?;
        match c.query_opt("SELECT 1 FROM public.content_embeddings WHERE seq = $1 AND model = $2", &[&seq, &model]).await {
            Ok(row) => Ok(row.is_some()),
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    Ok(false)
                } else {
                    Err(err)
                }
            }
        }
    }

    /// Persist a dense embedding vector for a person's memory event content row.
    pub(crate) async fn put_memory_embedding(&self, seq: i64, person: &str, emb: &Embedding) -> Result<()> {
        let c = self.pool().get().await?;
        let dim = emb.dim() as i32;
        let literal = emb.pg_literal();
        if let Err(e) = c
            .execute(
                "INSERT INTO public.content_embeddings (seq, person, model, dim, embedding, updated_at)
                 VALUES ($1, $2, $3, $4, $5::text::vector, now())
                 ON CONFLICT (seq) DO UPDATE SET person = EXCLUDED.person, model = EXCLUDED.model, dim = EXCLUDED.dim,
                     embedding = EXCLUDED.embedding, updated_at = now()",
                &[&seq, &person, &emb.model, &dim, &literal],
            )
            .await
        {
            let err = anyhow::Error::from(e);
            if !is_undefined_table(&err) {
                return Err(err);
            }
        }
        Ok(())
    }

    /// Extract and upsert entities, mentions, and directed links for one memory fact.
    pub(crate) async fn put_memory_entities(&self, seq: i64, person: &str, memory_id: &str, fact: &str, topic: Option<&str>, label: Label) -> Result<()> {
        let graph = extract_fact_entities(person, fact, topic);
        if graph.entities.is_empty() {
            return Ok(());
        }
        let mut c = self.pool().get().await?;
        let tx = c.transaction().await?;
        if let Err(e) = tx.execute("DELETE FROM public.entity_mentions WHERE source_seq = $1", &[&seq]).await {
            let err = anyhow::Error::from(e);
            if is_undefined_table(&err) {
                return Ok(());
            }
            return Err(err);
        }
        tx.execute("DELETE FROM public.entity_links WHERE source_seq = $1", &[&seq]).await?;
        for ent in &graph.entities {
            tx.execute(
                "INSERT INTO public.entities (id, person, kind, name, norm_name, updated_at)
                 VALUES ($1, $2, $3, $4, $5, now())
                 ON CONFLICT (person, kind, norm_name) DO UPDATE SET name = EXCLUDED.name, updated_at = now()",
                &[&ent.id, &person, &ent.kind, &ent.name, &ent.norm_name],
            )
            .await?;
            tx.execute(
                "INSERT INTO public.entity_mentions (entity_id, person, source_seq, memory_id, label_untrusted, label_private)
                 VALUES ($1, $2, $3, $4, $5, $6)
                 ON CONFLICT (entity_id, source_seq) DO NOTHING",
                &[&ent.id, &person, &seq, &memory_id, &label.untrusted, &label.private],
            )
            .await?;
        }
        for link in &graph.links {
            tx.execute(
                "INSERT INTO public.entity_links (person, src_id, rel, dst_id, source_seq, memory_id, label_untrusted, label_private)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (person, src_id, rel, dst_id, source_seq) DO NOTHING",
                &[&person, &link.src_id, &link.rel, &link.dst_id, &seq, &memory_id, &label.untrusted, &label.private],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Vector cosine search across a person's live memory seqs through `{role}_person` RLS.
    pub(crate) async fn search_vectors(&self, person: &str, seqs: &[i64], emb: &Embedding, limit: i64) -> Result<Vec<(i64, Value, f64)>> {
        if seqs.is_empty() || emb.values.is_empty() || limit <= 0 {
            return Ok(Vec::new());
        }
        let mut c = self.pool().get().await?;
        let tx = c.read_only_transaction().await?;
        tx.execute("SELECT set_config('role', $1, true), set_config('magnus.person', $2, true)", &[&self.reader(), &person]).await?;
        if !set_hnsw_params(&tx).await? {
            return Ok(Vec::new());
        }
        let dim = emb.dim() as i32;
        let literal = emb.pg_literal();
        let sql = match known_hnsw_dim(emb.dim()) {
            Some(d) => {
                let cast = super::rrf::hnsw_cast(d);
                format!(
                    "SELECT c.seq, c.body, ((ce.embedding::{cast}) <=> $4::text::{cast})::float8 AS dist
                 FROM public.content_embeddings ce
                 JOIN public.content c ON c.seq = ce.seq
                 WHERE ce.seq = ANY($1)
                   AND ce.model = $2
                   AND ce.dim = $3
                   AND ((ce.embedding::{cast}) <=> $4::text::{cast}) <= $5
                 ORDER BY dist ASC, c.seq DESC
                 LIMIT $6"
                )
            }
            None => "SELECT c.seq, c.body, (ce.embedding <=> $4::text::vector)::float8 AS dist
                 FROM public.content_embeddings ce
                 JOIN public.content c ON c.seq = ce.seq
                 WHERE ce.seq = ANY($1)
                   AND ce.model = $2
                   AND ce.dim = $3
                   AND (ce.embedding <=> $4::text::vector) <= $5
                 ORDER BY dist ASC, c.seq DESC
                 LIMIT $6"
                .to_string(),
        };
        let rows = match tx.query(&sql, &[&seqs, &emb.model, &dim, &literal, &MAX_VECTOR_COSINE_DISTANCE, &limit]).await {
            Ok(r) => r,
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    return Ok(Vec::new());
                }
                return Err(err);
            }
        };
        tx.commit().await?;
        Ok(rows.into_iter().map(|r| (r.get::<_, i64>(0), r.get::<_, Value>(1), r.get::<_, f64>(2))).collect())
    }

    /// Return the nearest live memory seqs with cosine similarity in `[-1.0, 1.0]` for semantic dedup.
    pub(crate) async fn nearest_memory_neighbors(&self, person: &str, seqs: &[i64], emb: &Embedding, limit: i64) -> Result<Vec<(i64, f32)>> {
        if seqs.is_empty() || emb.values.is_empty() || limit <= 0 {
            return Ok(Vec::new());
        }
        let mut c = self.pool().get().await?;
        let tx = c.read_only_transaction().await?;
        tx.execute("SELECT set_config('role', $1, true), set_config('magnus.person', $2, true)", &[&self.reader(), &person]).await?;
        if !set_hnsw_params(&tx).await? {
            return Ok(Vec::new());
        }
        let dim = emb.dim() as i32;
        let literal = emb.pg_literal();
        let sql = match known_hnsw_dim(emb.dim()) {
            Some(d) => {
                let cast = super::rrf::hnsw_cast(d);
                format!(
                    "SELECT ce.seq, (1.0 - ((ce.embedding::{cast}) <=> $4::text::{cast}))::float8 AS sim
                 FROM public.content_embeddings ce
                 WHERE ce.seq = ANY($1) AND ce.model = $2 AND ce.dim = $3
                 ORDER BY (ce.embedding::{cast}) <=> $4::text::{cast} ASC
                 LIMIT $5"
                )
            }
            None => "SELECT ce.seq, (1.0 - (ce.embedding <=> $4::text::vector))::float8 AS sim
                 FROM public.content_embeddings ce
                 WHERE ce.seq = ANY($1) AND ce.model = $2 AND ce.dim = $3
                 ORDER BY ce.embedding <=> $4::text::vector ASC
                 LIMIT $5"
                .to_string(),
        };
        let rows = match tx.query(&sql, &[&seqs, &emb.model, &dim, &literal, &limit]).await {
            Ok(r) => r,
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    return Ok(Vec::new());
                }
                return Err(err);
            }
        };
        tx.commit().await?;
        Ok(rows.into_iter().map(|r| (r.get::<_, i64>(0), r.get::<_, f64>(1) as f32)).collect())
    }

    /// 1-hop entity graph expansion across a person's live memory seqs through `{role}_person` RLS.
    pub(crate) async fn search_graph(&self, person: &str, seqs: &[i64], query: &str, limit: i64) -> Result<Vec<(i64, Value)>> {
        if seqs.is_empty() || limit <= 0 {
            return Ok(Vec::new());
        }
        let terms = query_entity_terms(query);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let norm_q = normalize_entity_name(query);
        let patterns: Vec<String> = terms.iter().map(|t| format!("%{}%", escape_like(t))).collect();
        let mut c = self.pool().get().await?;
        let tx = c.read_only_transaction().await?;
        tx.execute("SELECT set_config('role', $1, true), set_config('magnus.person', $2, true)", &[&self.reader(), &person]).await?;
        let sql = "WITH seeds AS (
                 SELECT id
                 FROM public.entities
                 WHERE norm_name = ANY($2)
                    OR ($3 <> '' AND norm_name % $3)
                    OR EXISTS (SELECT 1 FROM unnest($4::text[]) AS p WHERE norm_name LIKE p ESCAPE '\\')
             ),
             neighbor_ids AS (
                 SELECT id AS entity_id, 0 AS hop FROM seeds
                 UNION ALL
                 SELECT l.dst_id AS entity_id, 1 AS hop
                 FROM public.entity_links l
                 JOIN seeds s ON l.src_id = s.id
                 WHERE l.source_seq = ANY($1)
                 UNION ALL
                 SELECT l.src_id AS entity_id, 1 AS hop
                 FROM public.entity_links l
                 JOIN seeds s ON l.dst_id = s.id
                 WHERE l.source_seq = ANY($1)
             ),
             scored_mentions AS (
                 SELECT m.source_seq, MIN(n.hop) AS min_hop, COUNT(DISTINCT m.entity_id) AS matches
                 FROM public.entity_mentions m
                 JOIN neighbor_ids n ON n.entity_id = m.entity_id
                 WHERE m.source_seq = ANY($1)
                 GROUP BY m.source_seq
             )
             SELECT c.seq, c.body
             FROM scored_mentions sm
             JOIN public.content c ON c.seq = sm.source_seq
             ORDER BY sm.min_hop ASC, sm.matches DESC, c.seq DESC
             LIMIT $5";
        let rows = match tx.query(sql, &[&seqs, &terms, &norm_q, &patterns, &limit]).await {
            Ok(r) => r,
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    return Ok(Vec::new());
                }
                return Err(err);
            }
        };
        tx.commit().await?;
        Ok(rows.into_iter().map(|r| (r.get::<_, i64>(0), r.get::<_, Value>(1))).collect())
    }

    /// Return the person's live entity graph (`entities` and `links`), read through `{role}_person` RLS.
    pub(crate) async fn person_graph(&self, person: &str, live_seqs: &[i64]) -> Result<Value> {
        if live_seqs.is_empty() {
            return Ok(json!({ "entities": [], "links": [] }));
        }
        let mut c = self.pool().get().await?;
        let tx = c.read_only_transaction().await?;
        tx.execute("SELECT set_config('role', $1, true), set_config('magnus.person', $2, true)", &[&self.reader(), &person]).await?;
        let ent_rows = match tx
            .query(
                "SELECT e.id, e.kind, e.name, e.norm_name, array_agg(DISTINCT m.memory_id ORDER BY m.memory_id) AS memory_ids
                 FROM public.entities e
                 JOIN public.entity_mentions m ON m.entity_id = e.id
                 WHERE m.source_seq = ANY($1)
                 GROUP BY e.id, e.kind, e.name, e.norm_name
                 ORDER BY e.kind ASC, e.norm_name ASC",
                &[&live_seqs],
            )
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    return Ok(json!({ "entities": [], "links": [] }));
                }
                return Err(err);
            }
        };
        let link_rows = tx
            .query(
                "SELECT src_id, rel, dst_id, memory_id, label_untrusted, label_private
                 FROM public.entity_links
                 WHERE source_seq = ANY($1)
                 ORDER BY source_seq DESC, src_id ASC, rel ASC, dst_id ASC",
                &[&live_seqs],
            )
            .await?;
        tx.commit().await?;
        let entities: Vec<Value> = ent_rows
            .into_iter()
            .map(|r| {
                let memory_ids: Vec<String> = r.get(4);
                json!({
                    "id": r.get::<_, String>(0),
                    "kind": r.get::<_, String>(1),
                    "name": r.get::<_, String>(2),
                    "norm_name": r.get::<_, String>(3),
                    "memory_ids": memory_ids,
                })
            })
            .collect();
        let links: Vec<Value> = link_rows
            .into_iter()
            .map(|r| {
                json!({
                    "src_id": r.get::<_, String>(0),
                    "rel": r.get::<_, String>(1),
                    "dst_id": r.get::<_, String>(2),
                    "memory_id": r.get::<_, String>(3),
                    "label_untrusted": r.get::<_, bool>(4),
                    "label_private": r.get::<_, bool>(5),
                })
            })
            .collect();
        Ok(json!({ "entities": entities, "links": links }))
    }

    /// Delete every entity, mention, and link belonging to an erased person.
    pub(crate) async fn delete_person_graph(&self, person: &str) -> Result<()> {
        let c = self.pool().get().await?;
        for stmt in [
            "DELETE FROM public.entity_links WHERE person = $1",
            "DELETE FROM public.entity_mentions WHERE person = $1",
            "DELETE FROM public.entities WHERE person = $1",
            "DELETE FROM public.content_embeddings WHERE person = $1",
        ] {
            if let Err(e) = c.execute(stmt, &[&person]).await {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    return Ok(());
                }
                return Err(err);
            }
        }
        Ok(())
    }

    /// Delete entities with zero remaining live mentions after content deletion.
    pub(crate) async fn prune_orphan_entities(&self) -> Result<u64> {
        let c = self.pool().get().await?;
        match c.execute("DELETE FROM public.entities e WHERE NOT EXISTS (SELECT 1 FROM public.entity_mentions m WHERE m.entity_id = e.id)", &[]).await {
            Ok(n) => Ok(n),
            Err(e) => {
                let err = anyhow::Error::from(e);
                if is_undefined_table(&err) {
                    Ok(0)
                } else {
                    Err(err)
                }
            }
        }
    }
}

impl Kernel {
    /// Index entities and optional dense embedding for one persisted `Ev::Memory`.
    pub(crate) async fn index_memory_event(&self, seq: i64, m: &MemoryPayload, precomputed: Option<&Embedding>) {
        if let Err(e) = self.recall.put_memory_entities(seq, &m.person, &m.id, &m.fact, m.topic.as_deref(), m.label).await {
            tracing::warn!("index entities for memory {} ({seq}): {e:#}", m.id);
        }
        let emb_owned = if let Some(emb) = precomputed.cloned().or_else(|| self.recall.take_pending_embedding(&m.id)) {
            Some(emb)
        } else if let Some(cfg) = &self.cfg.knowledge.embeddings {
            let already = self.recall.has_memory_embedding(seq, &cfg.model).await.unwrap_or(false);
            if already {
                None
            } else {
                match self.embed_vec(Owner::Person(m.person.clone()), m.fact.trim()).await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!("embed memory {} ({seq}): {e:#}", m.id);
                        None
                    }
                }
            }
        } else {
            None
        };
        if let Some(emb) = emb_owned {
            if let Err(e) = self.recall.put_memory_embedding(seq, &m.person, &emb).await {
                tracing::warn!("store embedding for memory {} ({seq}): {e:#}", m.id);
            }
        }
    }

    /// Follow committed log events to keep memory embeddings and entity graphs current.
    pub(crate) async fn follow_retrieval(&self, es: &[Event]) {
        let mut erased_people: HashSet<String> = HashSet::new();
        let mut prune_orphans = false;
        for e in es {
            match &e.ev {
                Ev::Memory(m) => self.index_memory_event(e.seq, m, None).await,
                Ev::PersonErased { person } => {
                    erased_people.insert(person.clone());
                }
                Ev::Removed { .. } => prune_orphans = true,
                _ => {}
            }
        }
        for person in erased_people {
            if let Err(e) = self.recall.delete_person_graph(&person).await {
                tracing::warn!("delete graph for erased person {person}: {e:#}");
            }
        }
        if prune_orphans {
            if let Err(e) = self.recall.prune_orphan_entities().await {
                tracing::warn!("prune orphan entities: {e:#}");
            }
        }
    }
}
