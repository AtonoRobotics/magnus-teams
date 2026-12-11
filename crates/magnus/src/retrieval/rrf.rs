//! Reciprocal Rank Fusion (RRF) and pgvector HNSW dimension helpers.

use super::KNOWN_HNSW_DIMS;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// One item scored across retrieval channels by RRF.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedHit<K> {
    pub key: K,
    pub score: f64,
}

/// One weighted ranking list contributed to RRF fusion (ordered best-first).
#[derive(Clone, Debug)]
pub struct RrfChannel<K> {
    pub weight: f64,
    pub ranked: Vec<K>,
}

/// Deterministically combine ranked result channels using Reciprocal Rank Fusion:
/// `score(doc) = sum_over_channels( weight / (k + rank_1_based) )`.
///
/// Each channel deduplicates repeated keys (keeping earliest/best rank), ties are
/// broken by first-seen order across channels, and results are truncated to `limit`.
pub fn fuse<K: Eq + Hash + Clone>(channels: &[RrfChannel<K>], k: f64, limit: usize) -> Vec<RankedHit<K>> {
    if limit == 0 || !k.is_finite() || k < 0.0 {
        return Vec::new();
    }
    let mut scores: HashMap<K, (f64, usize)> = HashMap::new();
    let mut next_order = 0usize;
    for ch in channels {
        if !ch.weight.is_finite() || ch.weight <= 0.0 {
            continue;
        }
        let mut seen_in_channel: HashSet<K> = HashSet::with_capacity(ch.ranked.len());
        let mut rank_idx = 0usize;
        for item in &ch.ranked {
            if !seen_in_channel.insert(item.clone()) {
                continue;
            }
            rank_idx += 1;
            let contrib = ch.weight / (k + rank_idx as f64);
            scores.entry(item.clone()).and_modify(|(s, _)| *s += contrib).or_insert_with(|| {
                let ord = next_order;
                next_order += 1;
                (contrib, ord)
            });
        }
    }
    let mut ranked: Vec<(K, f64, usize)> = scores.into_iter().map(|(key, (score, order))| (key, score, order)).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    ranked.into_iter().take(limit).map(|(key, score, _)| RankedHit { key, score }).collect()
}

/// Return the matching HNSW dimension when a partial functional HNSW cosine
/// index exists for `dim`.
pub fn known_hnsw_dim(dim: usize) -> Option<u32> {
    u32::try_from(dim).ok().filter(|d| KNOWN_HNSW_DIMS.contains(d))
}

/// Type cast for HNSW index expressions and cosine queries (`vector(d)` for
/// `<= 2000` dims, `halfvec(d)` for `> 2000` dims per pgvector limits).
pub fn hnsw_cast(dim: u32) -> String {
    if dim <= super::MAX_HNSW_FLOAT32_DIM {
        format!("vector({dim})")
    } else {
        format!("halfvec({dim})")
    }
}

/// Operator class paired with `hnsw_cast(dim)`.
pub fn hnsw_ops(dim: u32) -> &'static str {
    if dim <= super::MAX_HNSW_FLOAT32_DIM {
        "vector_cosine_ops"
    } else {
        "halfvec_cosine_ops"
    }
}

/// Return true if a Postgres error indicates a missing table (`SQLSTATE 42P01`),
/// e.g. when a standalone unit test database skipped `migrate`.
pub fn is_undefined_table(err: &anyhow::Error) -> bool {
    err.chain().filter_map(|c| c.downcast_ref::<tokio_postgres::Error>()).any(|pg| pg.code() == Some(&tokio_postgres::error::SqlState::UNDEFINED_TABLE))
}
