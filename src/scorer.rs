use crate::types::Cluster;

const MIN_FREQUENCY: usize = 3;

pub fn score_clusters(clusters: &mut Vec<Cluster>) {
    for cluster in clusters.iter_mut() {
        let frequency = cluster.frequency as f64;

        // Project spread bonus: patterns across many projects are more valuable
        let project_spread = 1.0 + 0.5 * ((cluster.project_count as f64) - 1.0).clamp(0.0, 5.0);

        // Length bonus: longer messages = more complex tasks = more time saved
        let avg_len: f64 = cluster
            .messages
            .iter()
            .map(|m| m.raw.content.chars().count() as f64)
            .sum::<f64>()
            / cluster.messages.len().max(1) as f64;
        let length_bonus = 1.0 + (avg_len / 100.0).min(2.0);

        cluster.score = frequency * project_spread * length_bonus;
    }

    // Remove low-frequency clusters
    clusters.retain(|c| c.frequency >= MIN_FREQUENCY);

    // Sort by score descending
    clusters.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{NormalizedMessage, RawMessage};

    fn make_cluster(frequency: usize, project_count: usize, content: &str) -> Cluster {
        let messages: Vec<NormalizedMessage> = (0..frequency)
            .map(|_| NormalizedMessage {
                raw: RawMessage {
                    content: content.to_string(),
                    session_id: "s".to_string(),
                    project: "p".to_string(),
                    timestamp: String::new(),
                },
                normalized: content.to_lowercase(),
            })
            .collect();

        Cluster {
            id: 0,
            representative: content.to_lowercase(),
            sample_raw: content.to_string(),
            sample_raws: vec![content.to_string()],
            messages,
            frequency,
            project_count,
            score: 0.0,
        }
    }

    #[test]
    fn removes_low_frequency() {
        let mut clusters = vec![make_cluster(2, 1, "rare"), make_cluster(5, 1, "common")];
        score_clusters(&mut clusters);
        assert_eq!(clusters.len(), 1);
        assert_eq!(clusters[0].representative, "common");
    }

    #[test]
    fn sorts_by_score_descending() {
        let mut clusters = vec![make_cluster(3, 1, "low"), make_cluster(10, 3, "high")];
        score_clusters(&mut clusters);
        assert!(clusters[0].score > clusters[1].score);
        assert_eq!(clusters[0].representative, "high");
    }

    #[test]
    fn project_spread_increases_score() {
        let mut single = vec![make_cluster(5, 1, "single project")];
        let mut multi = vec![make_cluster(5, 4, "multi project")];
        score_clusters(&mut single);
        score_clusters(&mut multi);
        assert!(multi[0].score > single[0].score);
    }

    #[test]
    fn length_bonus_increases_score() {
        let mut short_clusters = vec![make_cluster(5, 1, "short")];
        let long_content = "a".repeat(200);
        let mut long_clusters = vec![make_cluster(5, 1, &long_content)];
        score_clusters(&mut short_clusters);
        score_clusters(&mut long_clusters);
        assert!(long_clusters[0].score > short_clusters[0].score);
    }

    #[test]
    fn empty_input() {
        let mut clusters = Vec::new();
        score_clusters(&mut clusters);
        assert!(clusters.is_empty());
    }
}
