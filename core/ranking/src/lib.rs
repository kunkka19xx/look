use look_indexing::Candidate;

pub const EXACT_MATCH_BONUS: i64 = 500;
pub const PREFIX_MATCH_BONUS: i64 = 200;
const USAGE_LOG_SCALE: f64 = 5.0;

pub fn rank_score(base_score: i64, query: &str, candidate: &Candidate, title_lower: &str) -> i64 {
    let mut score = base_score;

    if candidate.title.eq_ignore_ascii_case(query) {
        score += EXACT_MATCH_BONUS;
    }

    if title_lower.starts_with(query) {
        score += PREFIX_MATCH_BONUS;
    }

    // Log scaling keeps frequent items helpful without permanently dominating
    // weak textual matches.
    if candidate.use_count > 0 {
        score += ((candidate.use_count as f64).log2() * USAGE_LOG_SCALE) as i64;
    }

    if candidate.last_used_at_unix_s.is_some() {
        score += 25;
    }

    score
}

#[cfg(test)]
mod tests {
    use super::*;
    use look_indexing::CandidateKind;

    fn test_candidate(title: &str, use_count: u64, last_used: Option<i64>) -> Candidate {
        Candidate {
            id: "test".into(),
            kind: CandidateKind::App,
            title: title.into(),
            subtitle: None,
            path: "/test".into(),
            use_count,
            last_used_at_unix_s: last_used,
            ..Default::default()
        }
    }

    #[test]
    fn exact_match_gets_bonus() {
        let c = test_candidate("Safari", 0, None);
        let score = rank_score(100, "Safari", &c, "safari");
        assert!(score >= 100 + EXACT_MATCH_BONUS);
    }

    #[test]
    fn diacritic_title_does_not_get_exact_bonus() {
        let plain = test_candidate("Cafe", 0, None);
        let accented = test_candidate("Café", 0, None);
        let s_plain = rank_score(100, "cafe", &plain, "cafe");
        let s_accented = rank_score(100, "cafe", &accented, "cafe");
        assert_eq!(s_plain - s_accented, EXACT_MATCH_BONUS);
    }

    #[test]
    fn prefix_match_gets_bonus() {
        let c = test_candidate("Safari Browser", 0, None);
        let score = rank_score(100, "safari", &c, "safari browser");
        assert!(score >= 100 + PREFIX_MATCH_BONUS);
    }

    #[test]
    fn usage_count_boosts_score() {
        let no_usage = test_candidate("App", 0, None);
        let medium_usage = test_candidate("App", 10, None);
        let high_usage = test_candidate("App", 100, None);
        let s1 = rank_score(100, "app", &no_usage, "app");
        let s2 = rank_score(100, "app", &medium_usage, "app");
        let s3 = rank_score(100, "app", &high_usage, "app");
        assert!(s2 > s1);
        assert!(s3 > s2);
        assert!(s2 - s1 <= 20, "10 uses should stay bounded: {}", s2 - s1);
        assert!(s3 - s2 <= 20, "100 uses should flatten growth: {}", s3 - s2);
    }

    #[test]
    fn recent_usage_gives_bonus() {
        let never_used = test_candidate("App", 0, None);
        let recently_used = test_candidate("App", 0, Some(1_000_000));
        let s1 = rank_score(100, "x", &never_used, "app");
        let s2 = rank_score(100, "x", &recently_used, "app");
        assert!(s2 - s1 >= 25);
    }
}
