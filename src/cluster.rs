use std::collections::{HashMap, HashSet};

use strsim::normalized_levenshtein;

use crate::types::{Cluster, NormalizedMessage};

/// Pre-compute word set for a normalized message
fn word_set(s: &str) -> HashSet<String> {
    s.split_whitespace().map(|w| w.to_string()).collect()
}

/// Fast word-level Jaccard similarity using pre-computed word sets
fn jaccard_precomputed(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let intersection = a.iter().filter(|w| b.contains(*w)).count() as f64;
    let union = (a.len() + b.len()) as f64 - intersection;
    if union == 0.0 {
        return 0.0;
    }
    intersection / union
}

/// Similarity function optimized for speed:
/// - Short messages (<30 chars): use Levenshtein (needed for "commit & push" vs "Commit & push")
/// - Longer messages: Jaccard only (fast, and accurate for long text)
fn similarity(a: &str, a_words: &HashSet<String>, b: &str, b_words: &HashSet<String>) -> f64 {
    let avg_len = (a.len() + b.len()) / 2;

    if avg_len < 30 {
        // Short: Levenshtein is fast on short strings + Jaccard
        let lev = normalized_levenshtein(a, b);
        let jaccard = jaccard_precomputed(a_words, b_words);
        0.7 * lev + 0.3 * jaccard
    } else {
        // Long: Jaccard only — O(|words|) not O(|chars|^2)
        jaccard_precomputed(a_words, b_words)
    }
}

struct ClusterData {
    cluster_idx: usize,
    representative: String,
    rep_words: HashSet<String>,
}

pub fn cluster_messages(messages: Vec<NormalizedMessage>, threshold: f64) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    // Index: first_word -> list of cluster indices for fast lookup
    let mut first_word_index: HashMap<String, Vec<usize>> = HashMap::new();
    let mut cluster_data: Vec<ClusterData> = Vec::new();

    for msg in messages {
        let msg_words = word_set(&msg.normalized);
        let first_word = msg
            .normalized
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();

        let mut best_match: Option<(usize, f64)> = None;

        // Check clusters that share the same first word (fast path)
        // Also check all clusters for short messages (few clusters with short reps)
        let candidates: Vec<usize> = if msg.normalized.len() < 30 {
            // Short messages: check all clusters (there aren't that many short ones)
            (0..cluster_data.len()).collect()
        } else {
            // Long messages: only check clusters sharing at least one word
            let mut seen = HashSet::new();
            let mut cands = Vec::new();
            for word in &msg_words {
                if let Some(indices) = first_word_index.get(word) {
                    for &idx in indices {
                        if seen.insert(idx) {
                            cands.push(idx);
                        }
                    }
                }
            }
            // Also check first-word matches
            if let Some(indices) = first_word_index.get(&first_word) {
                for &idx in indices {
                    if seen.insert(idx) {
                        cands.push(idx);
                    }
                }
            }
            cands
        };

        for ci in candidates {
            let cd = &cluster_data[ci];
            let sim = similarity(
                &msg.normalized,
                &msg_words,
                &cd.representative,
                &cd.rep_words,
            );
            match best_match {
                Some((_, best_score)) if sim > best_score && sim >= threshold => {
                    best_match = Some((cd.cluster_idx, sim));
                }
                None if sim >= threshold => {
                    best_match = Some((cd.cluster_idx, sim));
                }
                _ => {}
            }
        }

        match best_match {
            Some((idx, _)) => {
                clusters[idx].messages.push(msg);
            }
            None => {
                let normalized = msg.normalized.clone();
                let raw_content = msg.raw.content.clone();
                let cluster_idx = clusters.len();
                let rep_words = msg_words;

                // Index all words of the representative for lookup
                for word in &rep_words {
                    first_word_index
                        .entry(word.clone())
                        .or_default()
                        .push(cluster_data.len());
                }

                cluster_data.push(ClusterData {
                    cluster_idx,
                    representative: normalized.clone(),
                    rep_words,
                });

                clusters.push(Cluster {
                    id: cluster_idx,
                    representative: normalized,
                    sample_raw: raw_content,
                    sample_raws: Vec::new(),
                    messages: vec![msg],
                    frequency: 0,
                    project_count: 0,
                    score: 0.0,
                });
            }
        }
    }

    // Recompute representatives and stats
    for (id, cluster) in clusters.iter_mut().enumerate() {
        cluster.id = id;
        cluster.frequency = cluster.messages.len();

        let projects: HashSet<&str> = cluster
            .messages
            .iter()
            .map(|m| m.raw.project.as_str())
            .collect();
        cluster.project_count = projects.len();

        // Find most common normalized form as representative
        let mut form_counts: Vec<(String, String, usize)> = Vec::new();
        for msg in &cluster.messages {
            let existing = form_counts
                .iter_mut()
                .find(|(n, _, _)| *n == msg.normalized);
            match existing {
                Some((_, _, count)) => *count += 1,
                None => form_counts.push((msg.normalized.clone(), msg.raw.content.clone(), 1)),
            }
        }
        form_counts.sort_by(|a, b| b.2.cmp(&a.2));
        if let Some((best_normalized, best_raw, _)) = form_counts.into_iter().next() {
            cluster.representative = best_normalized;
            cluster.sample_raw = best_raw;
        }

        // Store up to 5 unique sample raw messages
        let mut seen = HashSet::new();
        cluster.sample_raws = cluster
            .messages
            .iter()
            .filter_map(|m| {
                let key = m.raw.content.chars().take(100).collect::<String>();
                if seen.insert(key) {
                    Some(m.raw.content.clone())
                } else {
                    None
                }
            })
            .take(5)
            .collect();
    }

    clusters
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RawMessage;

    fn msg(content: &str, normalized: &str, project: &str) -> NormalizedMessage {
        NormalizedMessage {
            raw: RawMessage {
                content: content.to_string(),
                session_id: "s1".to_string(),
                project: project.to_string(),
                timestamp: String::new(),
            },
            normalized: normalized.to_string(),
        }
    }

    // --- jaccard_precomputed ---

    #[test]
    fn jaccard_identical_sets() {
        let a = word_set("hello world");
        assert_eq!(jaccard_precomputed(&a, &a), 1.0);
    }

    #[test]
    fn jaccard_disjoint_sets() {
        let a = word_set("hello world");
        let b = word_set("foo bar");
        assert_eq!(jaccard_precomputed(&a, &b), 0.0);
    }

    #[test]
    fn jaccard_partial_overlap() {
        let a = word_set("hello world foo");
        let b = word_set("hello world bar");
        let result = jaccard_precomputed(&a, &b);
        assert!((result - 0.5).abs() < 0.01); // 2 / 4
    }

    #[test]
    fn jaccard_empty_sets() {
        let a = word_set("");
        let b = word_set("");
        assert_eq!(jaccard_precomputed(&a, &b), 0.0);
    }

    // --- similarity ---

    #[test]
    fn similarity_identical_short() {
        let a = "commit push";
        let wa = word_set(a);
        let sim = similarity(a, &wa, a, &wa);
        assert!((sim - 1.0).abs() < 0.01);
    }

    #[test]
    fn similarity_identical_long() {
        let a = "this is a longer message that should use jaccard only";
        let wa = word_set(a);
        let sim = similarity(a, &wa, a, &wa);
        assert!((sim - 1.0).abs() < 0.01);
    }

    #[test]
    fn similarity_different_short() {
        let a = "commit push";
        let b = "delete branch";
        let wa = word_set(a);
        let wb = word_set(b);
        let sim = similarity(a, &wa, b, &wb);
        assert!(sim < 0.3);
    }

    // --- cluster_messages ---

    #[test]
    fn clusters_identical_messages() {
        let messages = vec![
            msg("commit & push", "commit push", "proj-a"),
            msg("commit & push", "commit push", "proj-b"),
            msg("commit & push", "commit push", "proj-a"),
        ];
        let clusters = cluster_messages(messages, 0.75);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].frequency, 3);
        assert_eq!(clusters[0].project_count, 2);
    }

    #[test]
    fn clusters_different_messages() {
        let messages = vec![
            msg("commit & push", "commit push", "proj-a"),
            msg("delete the branch", "delete the branch", "proj-b"),
        ];
        let clusters = cluster_messages(messages, 0.75);
        assert_eq!(clusters.len(), 2);
    }

    #[test]
    fn clusters_sample_raws_limited_to_five() {
        let messages: Vec<_> = (0..10)
            .map(|i| msg(&format!("commit variant {i}"), "commit variant", "proj"))
            .collect();
        let clusters = cluster_messages(messages, 0.75);
        assert_eq!(clusters[0].sample_raws.len(), 5);
    }

    #[test]
    fn clusters_empty_input() {
        let clusters = cluster_messages(Vec::new(), 0.75);
        assert!(clusters.is_empty());
    }

    #[test]
    fn clusters_representative_is_most_common() {
        // "commit push" (raw) appears 2x, "Commit & Push" appears 1x, "COMMIT PUSH" appears 1x
        // All share the same normalized form "commit push"
        // The most common raw form associated with the most common normalized form wins
        let messages = vec![
            msg("Commit & Push", "commit push", "proj"),
            msg("commit push", "commit push", "proj"),
            msg("commit push", "commit push", "proj"),
            msg("COMMIT PUSH", "commit push", "proj"),
        ];
        let clusters = cluster_messages(messages, 0.75);
        // representative is the normalized form (always the same here)
        assert_eq!(clusters[0].representative, "commit push");
        assert_eq!(clusters[0].frequency, 4);
    }
}
