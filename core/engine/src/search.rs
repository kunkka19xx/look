use crate::QueryEngine;
use crate::config::*;
use crate::query::ParsedQuery;
use crate::scoring::{
    ScoredMatch, contains_match_score, default_browse_score, finalize_top_k, kind_bias,
    looks_like_settings_query, path_depth_penalty, path_match_score, push_top_k,
    query_kind_penalty_with_settings_flag,
};
use look_indexing::{Candidate, CandidateIdKind, CandidateKind};
use look_matching::{
    fuzzy_quality_bonus_prepared, fuzzy_score_prepared, pinyin_title_score, prepare_pinyin_query,
    prepare_query,
};
use look_ranking::rank_score;
use regex::RegexBuilder;
use std::collections::{BinaryHeap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

const RERANK_POOL_MULTIPLIER: usize = 4;
const RERANK_TOP_N: usize = 80;
const RERANK_MIN_QUERY_CHARS: usize = 3;
const REGEX_SIZE_LIMIT_BYTES: usize = 1024 * 1024;
const SCORE_ALIAS_TITLE_MATCH: i64 = 1_520;
const SCORE_ALIAS_SUBTITLE_MATCH: i64 = 1_260;
/// Exact+prefix bonus matching `look_ranking::rank_score` (`500 + 200`),
/// applied to exact full-pinyin matches on multi-Han titles (`微信` for
/// `weixin`) so a Chinese app outranks a same-name Latin folder (`WeiXin`)
/// while still trailing a same-kind Latin title (`Weixin`).
const PINYIN_EXACT_RANK_BONUS: i64 = 700;
/// How much wider than `limit` to search when source rows may shadow walker
/// rows. Only source blocks pointed inside a scan root can shadow anything, so
/// every row being a duplicate is not a real shape; 2x absorbs it and costs one
/// extra pass over an already-bounded heap.
const SHADOW_OVERFETCH: usize = 2;

fn top_limit(mut ranked: Vec<(u32, i64)>, limit: usize) -> Vec<(u32, i64)> {
    ranked.truncate(limit);
    ranked
}

impl QueryEngine {
    fn has_term_boundary_match(haystack: &str, term: &str) -> bool {
        if term.is_empty() {
            return false;
        }

        for (start, _) in haystack.match_indices(term) {
            let end = start + term.len();
            let left_ok = haystack[..start]
                .chars()
                .next_back()
                .is_none_or(|ch| !ch.is_alphanumeric());
            let right_ok = haystack[end..]
                .chars()
                .next()
                .is_none_or(|ch| !ch.is_alphanumeric());
            if left_ok && right_ok {
                return true;
            }
        }

        false
    }
    fn alias_terms_for_query<'a>(
        &'a self,
        normalized_query: &str,
        kind_filter: Option<&CandidateKind>,
    ) -> Option<&'a Vec<String>> {
        if normalized_query.is_empty() {
            return None;
        }

        if let Some(kind) = kind_filter
            && *kind != CandidateKind::App
        {
            return None;
        }

        self.search_aliases.get(normalized_query)
    }

    fn alias_match_score(
        alias_terms: &[String],
        title_search: &str,
        subtitle_search: Option<&str>,
    ) -> Option<i64> {
        let mut best = None;
        for term in alias_terms {
            if Self::has_term_boundary_match(title_search, term) {
                best = Some(best.unwrap_or(0).max(SCORE_ALIAS_TITLE_MATCH));
            }

            if subtitle_search.is_some_and(|subtitle| Self::has_term_boundary_match(subtitle, term))
            {
                best = Some(best.unwrap_or(0).max(SCORE_ALIAS_SUBTITLE_MATCH));
            }
        }
        best
    }

    /// Both narrowings a query can carry, checked before a candidate is scored
    /// rather than after. A scope that filtered the ranked list instead would
    /// lose its block's rows to the cutoff on any common word.
    fn passes(
        candidate: &crate::IndexedCandidate,
        kind_filter: Option<&CandidateKind>,
        scope: Option<&str>,
    ) -> bool {
        kind_filter.is_none_or(|kind| &candidate.candidate.kind == kind)
            && scope.is_none_or(|block| {
                CandidateIdKind::source_id_of(&candidate.candidate.id) == Some(block)
            })
    }

    fn search_empty_query(
        &self,
        kind_filter: Option<&CandidateKind>,
        scope: Option<&str>,
        limit: usize,
    ) -> Vec<(u32, i64)> {
        // Empty-query mode is a browse ranking pass: usage + recency, no text matching.
        let now_unix_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        let mut top = BinaryHeap::new();
        for (idx, candidate) in self.candidates.iter().enumerate() {
            if !Self::passes(candidate, kind_filter, scope) {
                continue;
            }
            let score = default_browse_score(&candidate.candidate, now_unix_s);
            push_top_k(
                &mut top,
                ScoredMatch::new(idx as u32, score, &candidate.candidate.title),
                limit,
            );
        }

        finalize_top_k(top)
    }

    pub(crate) fn search_files_indices(
        &self,
        filter: &crate::FileFilter,
        limit: usize,
    ) -> Vec<(u32, i64)> {
        if limit == 0 {
            return vec![];
        }
        let exts = extensions_for(&filter.categories);
        let want_folder = filter.categories.iter().any(|c| c == "folder");
        let only_folder = want_folder && filter.categories.iter().all(|c| c == "folder");
        let want_screenshot = filter.categories.iter().any(|c| c == "screenshot");
        // Extensions of every OTHER requested category, so a candidate that
        // satisfies one of them is not also forced through the screenshot gate.
        let other_exts: Vec<&'static str> = if want_screenshot {
            let others: Vec<String> = filter
                .categories
                .iter()
                .filter(|c| *c != "screenshot")
                .cloned()
                .collect();
            extensions_for(&others)
        } else {
            Vec::new()
        };
        let type_gated = !filter.categories.is_empty();
        let terms = filter.terms.trim().to_lowercase();

        let mut matches: Vec<(u32, i64)> = Vec::new();
        for (idx, c) in self.candidates.iter().enumerate() {
            let cand = &c.candidate;
            let is_file = cand.kind == CandidateKind::File;
            let is_folder = cand.kind == CandidateKind::Folder;
            if !is_file && !is_folder {
                continue; // apps and processes are never file-recall results
            }
            if only_folder && !is_folder {
                continue;
            }
            // A type-named query ("pdfs", "screenshots") means files, not folders.
            if type_gated && !want_folder && is_folder {
                continue;
            }
            if is_file && !exts.is_empty() && !exts.contains(&ext_of(&cand.path).as_str()) {
                continue;
            }
            // "screenshots" is a PATH heuristic, not an extension, so it must
            // gate only its own category: asking for "screenshots and pdfs"
            // must not drop every pdf whose path lacks the word.
            if want_screenshot && is_file {
                let p = cand.path.to_lowercase();
                let looks_like_screenshot = p.contains("screenshot") || p.contains("screen shot");
                let matches_other_category =
                    !other_exts.is_empty() && other_exts.contains(&ext_of(&cand.path).as_str());
                if !looks_like_screenshot && !matches_other_category {
                    continue;
                }
            }
            let recency = cand.fs_modified_at_unix_s.unwrap_or(0);
            if let (Some(start), Some(end)) = (filter.start, filter.end)
                && (recency < start || recency > end)
            {
                continue;
            }
            if !filter.locations.is_empty() {
                let path = cand.path.to_lowercase();
                let in_location = filter
                    .locations
                    .iter()
                    .any(|loc| location_folder(loc).is_some_and(|f| path.contains(f)));
                if !in_location {
                    continue;
                }
            }
            if !terms.is_empty()
                && !c.title_search.contains(&terms)
                && !cand.path.to_lowercase().contains(&terms)
            {
                continue;
            }
            matches.push((idx as u32, recency));
        }

        // Most-recent first; stable tie-break by title.
        matches.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| {
                self.candidates[a.0 as usize]
                    .candidate
                    .title
                    .cmp(&self.candidates[b.0 as usize].candidate.title)
            })
        });
        matches.truncate(limit);
        matches
    }

    fn search_recent_query(
        &self,
        normalized_query: &str,
        scope: Option<&str>,
        limit: usize,
    ) -> Vec<(u32, i64)> {
        // Recent view: files/folders the user has actually opened (last_used_at
        // set), most-recently-opened first. Apps and never-opened items are
        // excluded. Optional filter text narrows by title/path substring.
        let mut matches: Vec<(u32, i64)> = Vec::new();
        for (idx, candidate) in self.candidates.iter().enumerate() {
            if !Self::passes(candidate, None, scope) {
                continue;
            }
            let kind = &candidate.candidate.kind;
            if *kind != CandidateKind::File && *kind != CandidateKind::Folder {
                continue;
            }
            // Recency blends "opened through Look" (last_used) with "appeared/
            // changed on disk" (fs_modified) so freshly downloaded/captured files
            // surface even before the user opens them. Items with neither are out.
            let recency = match (
                candidate.candidate.last_used_at_unix_s,
                candidate.candidate.fs_modified_at_unix_s,
            ) {
                (Some(a), Some(b)) => a.max(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => continue,
            };
            if !normalized_query.is_empty()
                && !candidate.title_search.contains(normalized_query)
                && !candidate.path_search.contains(normalized_query)
            {
                continue;
            }
            matches.push((idx as u32, recency));
        }

        // Most recent first; tie-break by title for a stable order.
        matches.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| {
                let title_a = &self.candidates[a.0 as usize].candidate.title;
                let title_b = &self.candidates[b.0 as usize].candidate.title;
                title_a.cmp(title_b)
            })
        });
        matches.truncate(limit);
        matches
    }

    fn search_regex_query(
        &self,
        raw_query: Option<&String>,
        kind_filter: Option<&CandidateKind>,
        scope: Option<&str>,
        limit: usize,
    ) -> Vec<(u32, i64)> {
        // Invalid or oversized regex patterns fail closed to an empty result set.
        let Some(regex) = raw_query.and_then(|pattern| {
            RegexBuilder::new(pattern)
                .case_insensitive(true)
                .size_limit(REGEX_SIZE_LIMIT_BYTES)
                .build()
                .ok()
        }) else {
            return vec![];
        };

        let mut top = BinaryHeap::new();
        for (idx, candidate) in self.candidates.iter().enumerate() {
            if !Self::passes(candidate, kind_filter, scope) {
                continue;
            }
            let title_match = regex.is_match(&candidate.candidate.title);
            let path_match = regex.is_match(&candidate.candidate.path);
            let subtitle_match = candidate
                .candidate
                .subtitle
                .as_ref()
                .is_some_and(|subtitle| regex.is_match(subtitle));

            if !(title_match || path_match || subtitle_match) {
                continue;
            }

            let regex_score = match (title_match, path_match, subtitle_match) {
                (true, true, _) => SCORE_REGEX_TITLE_AND_PATH,
                (true, false, _) => SCORE_REGEX_TITLE_ONLY,
                (false, true, _) => SCORE_REGEX_PATH_ONLY,
                (false, false, true) => SCORE_REGEX_SUBTITLE_ONLY,
                _ => SCORE_REGEX_PATH_ONLY,
            };

            let final_score = regex_score
                + kind_bias(&candidate.candidate)
                + self.source_bias(&candidate.candidate)
                + path_depth_penalty(&candidate.candidate);
            push_top_k(
                &mut top,
                ScoredMatch::new(idx as u32, final_score, &candidate.candidate.title),
                limit,
            );
        }

        finalize_top_k(top)
    }

    fn search_text_query(
        &self,
        normalized_query: &str,
        kind_filter: Option<&CandidateKind>,
        scope: Option<&str>,
        limit: usize,
    ) -> Vec<(u32, i64)> {
        // Stage 1: fast retrieval over all candidates into a bounded top-K pool.
        let prepared_query = prepare_query(normalized_query);
        // Pinyin matching is only for pure ASCII-letter queries; anything with
        // Han, digits, regex or path characters stays out of this path.
        let pinyin_query = self
            .pinyin_search_enabled
            .then(|| prepare_pinyin_query(normalized_query))
            .flatten();
        let mut top = BinaryHeap::new();
        let has_path_hint = normalized_query.contains('/');
        // Query-level flag reused across all candidates in this search pass.
        let settings_query = looks_like_settings_query(normalized_query);
        let pool_limit = (limit.saturating_mul(RERANK_POOL_MULTIPLIER)).max(RERANK_TOP_N);
        let alias_terms = self.alias_terms_for_query(normalized_query, kind_filter);

        for (idx, candidate) in self.candidates.iter().enumerate() {
            if !Self::passes(candidate, kind_filter, scope) {
                continue;
            }
            // Use precomputed normalized strings from IndexedCandidate.
            // This avoids normalize_for_search allocations in the hot loop.
            let title_score = fuzzy_score_prepared(&prepared_query, &candidate.title_search);
            // Settings subtitles carry the pane's aliases, and they used to be
            // scored only for settings-shaped queries. That left every alias
            // unreachable otherwise: `wifi` could not find Wi-Fi, because the
            // title normalizes to `wi-fi` and only the alias spells it joined.
            // The penalty in `query_kind_penalty_with_settings_flag` is what
            // keeps panes off unrelated queries, so the suppression only ever
            // cost reachability. The regex path never had it either.
            let subtitle_search = candidate.subtitle_search.as_deref();
            let subtitle_score = subtitle_search
                .as_ref()
                .and_then(|subtitle| fuzzy_score_prepared(&prepared_query, subtitle))
                .map(|value| value / 2);
            let contains_score =
                contains_match_score(normalized_query, &candidate.title_search, subtitle_search);
            // Scored like a subtitle, and for the same reason: it says where the
            // row came from, not what the row is.
            let keywords_score = candidate
                .keywords_search
                .as_deref()
                .and_then(|keywords| fuzzy_score_prepared(&prepared_query, keywords))
                .map(|value| value / 2);
            // Pinyin fallback for Han titles: `weixin` and `wx` reach `微信`.
            // The haystacks were converted once at load time, so this costs
            // nothing for titles without Han characters.
            let (pinyin_score, pinyin_exact_bonus) =
                match (pinyin_query.as_deref(), candidate.title_pinyin.as_ref()) {
                    (Some(query), Some(title)) => {
                        let score = pinyin_title_score(query, title);
                        let bonus = if score.is_some() && title.is_multi_han_exact_full(query) {
                            PINYIN_EXACT_RANK_BONUS
                        } else {
                            0
                        };
                        (score, bonus)
                    }
                    _ => (None, 0),
                };
            let path_score = if has_path_hint {
                path_match_score(normalized_query, &candidate.path_search)
            } else {
                None
            };
            let alias_score = alias_terms.and_then(|terms| {
                if candidate.candidate.kind == CandidateKind::App {
                    // Alias boosts are app-only to avoid distorting file/folder
                    // ranking.
                    return Self::alias_match_score(
                        terms,
                        &candidate.title_search,
                        subtitle_search,
                    );
                }
                // Except for a block's own rows, which is what a declared
                // `aliases` names. It reaches them through their keywords, so no
                // file's text is involved and no file's ranking moves.
                let keywords = candidate.keywords_search.as_deref()?;
                Self::alias_match_score(terms, keywords, None)
            });

            let base = [
                title_score,
                subtitle_score,
                contains_score,
                path_score,
                alias_score,
                keywords_score,
                pinyin_score,
            ]
            .into_iter()
            .flatten()
            .max();

            let Some(base) = base else {
                continue;
            };

            let final_score = rank_score(
                base,
                normalized_query,
                &candidate.candidate,
                &candidate.title_search,
            ) + pinyin_exact_bonus
                + kind_bias(&candidate.candidate)
                + self.source_bias(&candidate.candidate)
                // Reuse precomputed query kind to keep this hot loop allocation-free.
                + query_kind_penalty_with_settings_flag(settings_query, &candidate.candidate)
                + path_depth_penalty(&candidate.candidate);
            push_top_k(
                &mut top,
                ScoredMatch::new(idx as u32, final_score, &candidate.candidate.title),
                pool_limit,
            );
        }

        let mut ranked = finalize_top_k(top);

        if normalized_query.chars().count() < RERANK_MIN_QUERY_CHARS {
            return top_limit(ranked, limit);
        }

        // Stage 2: quality rerank only the leading window to keep latency bounded.
        // Two-stage retrieval:
        // 1) fast scorer over full candidate set
        // 2) quality rerank only on top-N candidates to keep latency predictable
        let rerank_count = ranked.len().min(RERANK_TOP_N);
        for entry in ranked.iter_mut().take(rerank_count) {
            // Reuse the precomputed normalized title from IndexedCandidate rather
            // than re-normalizing here on every rerank.
            let title_search = &self.candidates[entry.0 as usize].title_search;
            entry.1 += fuzzy_quality_bonus_prepared(&prepared_query, title_search);
        }

        ranked.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| {
                let title_a = &self.candidates[a.0 as usize].candidate.title;
                let title_b = &self.candidates[b.0 as usize].candidate.title;
                title_a.cmp(title_b)
            })
        });
        top_limit(ranked, limit)
    }

    pub fn search_scored(&self, query: &str, limit: usize) -> Vec<(Candidate, i64)> {
        if limit == 0 {
            return vec![];
        }

        // `obsnote inv` searches obsnote's rows for `inv`. The rest of the
        // line is the query from here on, so everything below ranks it the
        // ordinary way and only the final filter knows a scope was named.
        let scoped = self.scoped(query);
        let query = scoped.map_or(query, |(_, rest)| rest);

        let parsed_query = ParsedQuery::from_input(query);
        let kind_filter = parsed_query.kind_filter.as_ref();

        // Shadowed rows are dropped AFTER ranking, so asking for exactly `limit`
        // and then filtering would return fewer rows than the caller asked for
        // and leave matches below the cutoff unshown. Over-fetch enough to
        // absorb the drops, filter, then truncate.
        let fetch = limit.saturating_mul(SHADOW_OVERFETCH).max(limit);
        let block = scoped.map(|(block, _)| block);
        let indices = if parsed_query.is_recent {
            self.search_recent_query(&parsed_query.normalized_query, block, fetch)
        } else if parsed_query.normalized_query.is_empty() && !parsed_query.is_regex {
            self.search_empty_query(kind_filter, block, fetch)
        } else if parsed_query.is_regex {
            self.search_regex_query(parsed_query.raw_query.as_ref(), kind_filter, block, fetch)
        } else {
            self.search_text_query(&parsed_query.normalized_query, kind_filter, block, fetch)
        };

        // A line opening with an argument-taking block's word names that row
        // outright, so it leads whatever the text score made of the rest.
        // Not inside a scope: the rest of the line is what to match, and
        // pinning another block's row would put it above the scoped results.
        let named = scoped.is_none().then(|| self.arg_row(query)).flatten();
        let indices = match named.as_ref() {
            Some((named, _)) => {
                let named = *named;
                let mut pinned = vec![(named, crate::config::PIN_ARG_ROW)];
                pinned.extend(indices.into_iter().filter(|(idx, _)| *idx != named));
                pinned
            }
            None => indices,
        };

        // Materialize Candidates only for the final top-K - the hot scoring loop
        // kept everything as (index, score) pairs to avoid per-push clones.
        top_limit(self.drop_source_shadowed(indices), limit)
            .into_iter()
            .map(|(idx, score)| {
                let mut candidate = self.candidates[idx as usize].candidate.clone();
                // The row says what it will do with the line, so Enter is not
                // a guess. Here, not in `search`: the compact payload the
                // shells read builds its rows straight from this.
                if let Some((named, arg)) = named.as_ref()
                    && *named == idx
                {
                    candidate.subtitle = Some(arg.clone().into());
                }
                (candidate, score)
            })
            .collect()
    }

    /// A folder source pointed inside a scan root produces a row for a path the
    /// file walker already indexed. Both are the same thing to the user, so only
    /// one may appear, and the source's row is the one that carries the source's
    /// name and its actions.
    pub(crate) fn drop_source_shadowed(&self, ranked: Vec<(u32, i64)>) -> Vec<(u32, i64)> {
        let source_paths: HashSet<&str> = ranked
            .iter()
            .map(|(idx, _)| &self.candidates[*idx as usize].candidate)
            .filter(|candidate| Self::is_source_row(candidate))
            .map(|candidate| candidate.path.as_ref())
            .collect();

        if source_paths.is_empty() {
            return ranked;
        }

        ranked
            .into_iter()
            .filter(|(idx, _)| {
                let candidate = &self.candidates[*idx as usize].candidate;
                Self::is_source_row(candidate) || !source_paths.contains(candidate.path.as_ref())
            })
            .collect()
    }

    fn is_source_row(candidate: &Candidate) -> bool {
        candidate.id.starts_with(CandidateIdKind::PREFIX_SOURCE)
    }
}

/// File extensions for each file-recall category (empty for `folder`).
fn extensions_for(categories: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for c in categories {
        let exts: &[&str] = match c.as_str() {
            "pdf" => &["pdf"],
            "image" | "screenshot" => &["png", "jpg", "jpeg", "heic", "gif", "tiff", "bmp", "webp"],
            "movie" => &["mp4", "mov", "m4v", "avi", "mkv", "webm"],
            "audio" => &["mp3", "m4a", "wav", "aac", "flac", "aiff"],
            "document" => &["doc", "docx", "pages", "txt", "rtf", "md", "odt"],
            "spreadsheet" => &["xls", "xlsx", "numbers", "csv", "ods"],
            "presentation" => &["ppt", "pptx", "key", "odp"],
            "archive" => &["zip", "tar", "gz", "rar", "7z", "dmg"],
            _ => &[],
        };
        out.extend_from_slice(exts);
    }
    out
}

/// Lowercased extension of the filename in `path` (empty when none).
fn ext_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_lowercase(),
        None => String::new(),
    }
}

/// Path fragment a location hint scopes to.
fn location_folder(loc: &str) -> Option<&'static str> {
    match loc {
        "downloads" => Some("/downloads/"),
        "desktop" => Some("/desktop/"),
        "documents" => Some("/documents/"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::QueryEngine;
    use look_indexing::{Candidate, CandidateKind};

    #[test]
    fn a_source_row_hides_the_file_walker_row_for_the_same_path() {
        // A folder source pointed inside a scan root indexes paths the file
        // walker already has. The user sees one project, not two, and the row
        // they get is the source's, which knows its name and its actions.
        let walked = Candidate::new(
            "folder:/u/dev/look",
            CandidateKind::Folder,
            "look",
            "/u/dev/look",
        );
        let from_source = Candidate::new(
            "src:projects:/u/dev/look",
            CandidateKind::Folder,
            "look",
            "/u/dev/look",
        );
        let unrelated = Candidate::new(
            "folder:/u/dev/other",
            CandidateKind::Folder,
            "look-alike",
            "/u/dev/other",
        );
        let engine = QueryEngine::new(vec![walked, from_source, unrelated]);

        let ids: Vec<String> = engine
            .search_scored("look", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();

        assert!(ids.contains(&"src:projects:/u/dev/look".to_string()));
        assert!(
            !ids.contains(&"folder:/u/dev/look".to_string()),
            "the walker row is shadowed by the source row: {ids:?}"
        );
        assert!(
            ids.contains(&"folder:/u/dev/other".to_string()),
            "a different path is untouched: {ids:?}"
        );
    }

    #[test]
    fn a_row_that_declares_its_own_subtitle_is_still_found_by_its_block() {
        // The block name used to reach its rows only because it sat in their
        // subtitle. A row declaring one (`format = "json"`) would otherwise
        // become unreachable by the word the user typed to build it.
        let mut declared = Candidate::new("src:branches:main", CandidateKind::Action, "main", "");
        declared.subtitle = Some("3 months ago, someone".into());

        let engine = QueryEngine::new(vec![declared]);
        let ids: Vec<String> = engine
            .search_scored("branches", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();

        assert_eq!(ids, ["src:branches:main"]);
    }

    #[test]
    fn a_shadowed_pair_does_not_cost_the_caller_a_row() {
        // Filtering after the limit would return 1 row for limit=2, hiding a
        // match that was ranked below the cutoff.
        let engine = QueryEngine::new(vec![
            Candidate::new(
                "folder:/u/dev/look",
                CandidateKind::Folder,
                "look",
                "/u/dev/look",
            ),
            Candidate::new(
                "src:projects:/u/dev/look",
                CandidateKind::Folder,
                "look",
                "/u/dev/look",
            ),
            Candidate::new(
                "folder:/u/dev/look-alike",
                CandidateKind::Folder,
                "look-alike",
                "/u/dev/look-alike",
            ),
        ]);

        let ids: Vec<String> = engine
            .search_scored("look", 2)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();

        assert_eq!(ids.len(), 2, "the limit is still filled: {ids:?}");
        assert!(ids.contains(&"src:projects:/u/dev/look".to_string()));
        assert!(ids.contains(&"folder:/u/dev/look-alike".to_string()));
    }

    #[test]
    fn without_a_source_row_nothing_is_dropped() {
        let engine = QueryEngine::new(vec![
            Candidate::new(
                "folder:/u/dev/look",
                CandidateKind::Folder,
                "look",
                "/u/dev/look",
            ),
            Candidate::new(
                "file:/u/dev/look.md",
                CandidateKind::File,
                "look.md",
                "/u/dev/look.md",
            ),
        ]);
        assert_eq!(engine.search_scored("look", 10).len(), 2);
    }

    fn recent_engine() -> QueryEngine {
        let mut older = Candidate::new("file:old", CandidateKind::File, "old.txt", "/x/old.txt");
        older.last_used_at_unix_s = Some(100);
        let mut newer = Candidate::new("file:new", CandidateKind::File, "new.txt", "/x/new.txt");
        newer.last_used_at_unix_s = Some(200);
        let mut folder = Candidate::new(
            "folder:proj",
            CandidateKind::Folder,
            "project",
            "/x/project",
        );
        folder.last_used_at_unix_s = Some(150);
        // Never opened - must be excluded.
        let never = Candidate::new(
            "file:never",
            CandidateKind::File,
            "never.txt",
            "/x/never.txt",
        );
        // An app, even if recently used, must be excluded from recent files/folders.
        let mut app = Candidate::new(
            "app:safari",
            CandidateKind::App,
            "Safari",
            "/Applications/Safari.app",
        );
        app.last_used_at_unix_s = Some(999);
        QueryEngine::new(vec![older, newer, folder, never, app])
    }

    #[test]
    fn recent_orders_by_last_used_descending() {
        let engine = recent_engine();
        let results = engine.search_scored("rc\"", 10);
        let ids: Vec<&str> = results.iter().map(|(c, _)| c.id.as_ref()).collect();
        assert_eq!(ids, vec!["file:new", "folder:proj", "file:old"]);
    }

    #[test]
    fn recent_excludes_apps_and_never_opened() {
        let engine = recent_engine();
        let results = engine.search_scored("rc\"", 10);
        assert!(results.iter().all(|(c, _)| c.kind != CandidateKind::App));
        assert!(results.iter().all(|(c, _)| c.last_used_at_unix_s.is_some()));
        assert_eq!(results.len(), 3);
    }

    #[test]
    fn recent_includes_newly_modified_files_not_yet_opened() {
        // A just-downloaded/screenshotted file: fs_modified set, never opened.
        let mut downloaded =
            Candidate::new("file:dl", CandidateKind::File, "shot.png", "/x/shot.png");
        downloaded.fs_modified_at_unix_s = Some(500);
        // Opened a while ago.
        let mut opened = Candidate::new("file:old", CandidateKind::File, "old.txt", "/x/old.txt");
        opened.last_used_at_unix_s = Some(100);
        // Recently opened but old on disk → ranks by the opened time (the max).
        let mut both = Candidate::new("file:both", CandidateKind::File, "both.txt", "/x/both.txt");
        both.last_used_at_unix_s = Some(700);
        both.fs_modified_at_unix_s = Some(50);
        let engine = QueryEngine::new(vec![downloaded, opened, both]);

        let results = engine.search_scored("rc\"", 10);
        let ids: Vec<&str> = results.iter().map(|(c, _)| c.id.as_ref()).collect();
        assert_eq!(ids, vec!["file:both", "file:dl", "file:old"]);
    }

    #[test]
    fn recent_filter_text_narrows_the_set() {
        let engine = recent_engine();
        let results = engine.search_scored("rc\"new", 10);
        let ids: Vec<&str> = results.iter().map(|(c, _)| c.id.as_ref()).collect();
        assert_eq!(ids, vec!["file:new"]);
    }

    #[test]
    fn term_boundary_match_rejects_inner_substring() {
        assert!(!QueryEngine::has_term_boundary_match(
            "archive utility",
            "arc"
        ));
    }

    #[test]
    fn term_boundary_match_accepts_full_token() {
        assert!(QueryEngine::has_term_boundary_match("arc browser", "arc"));
        assert!(QueryEngine::has_term_boundary_match("arc-browser", "arc"));
    }

    #[test]
    fn pinyin_queries_find_han_titles() {
        let engine = QueryEngine::new(vec![
            Candidate::new("app:weixin", CandidateKind::App, "微信", "/apps/weixin"),
            Candidate::new(
                "app:tengxun",
                CandidateKind::App,
                "腾讯会议",
                "/apps/tengxun",
            ),
        ]);

        for query in ["weixin", "wx", "wei xin", "wei'xin"] {
            let ids: Vec<String> = engine
                .search_scored(query, 10)
                .into_iter()
                .map(|(candidate, _)| candidate.id.to_string())
                .collect();
            assert_eq!(
                ids.first().map(String::as_str),
                Some("app:weixin"),
                "query {query}: {ids:?}"
            );
        }

        // Initials reach the title `腾讯会议` as `txhy`.
        let ids: Vec<String> = engine
            .search_scored("txhy", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert!(ids.contains(&"app:tengxun".to_string()), "{ids:?}");
    }

    #[test]
    fn pinyin_search_enabled_false_disables_pinyin_but_keeps_han_matches() {
        let mut config = crate::RuntimeConfig::default();
        config.pinyin_search_enabled = false;
        let disabled_engine = QueryEngine::new_with_config(
            vec![
                Candidate::new("app:a", CandidateKind::App, "微信", "/apps/a"),
                Candidate::new("app:b", CandidateKind::App, "腾讯会议", "/apps/b"),
            ],
            &config,
        );
        for query in ["weixin", "wx", "txhy"] {
            assert!(
                disabled_engine.search_scored(query, 10).is_empty(),
                "pinyin query {query} should not match when pinyin_search_enabled=false"
            );
        }
        assert!(
            disabled_engine
                .candidates
                .iter()
                .all(|c| c.title_pinyin.is_none()),
            "pinyin index should not be computed when pinyin_search_enabled=false"
        );
        for query in ["微信", "信", "腾讯"] {
            assert!(
                !disabled_engine.search_scored(query, 10).is_empty(),
                "Han query {query} should still match when pinyin_search_enabled=false"
            );
        }
    }

    #[test]
    fn pinyin_matches_stay_below_real_title_matches() {
        let engine = QueryEngine::new(vec![
            Candidate::new("app:weixin", CandidateKind::App, "微信", "/apps/weixin"),
            Candidate::new(
                "app:weixin-latin",
                CandidateKind::App,
                "Weixin",
                "/apps/weixin-latin",
            ),
            Candidate::new(
                "app:weixin-diacritic",
                CandidateKind::App,
                "Wéixìn",
                "/apps/weixin-diacritic",
            ),
        ]);

        let ids: Vec<String> = engine
            .search_scored("weixin", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(
            ids,
            ["app:weixin-latin", "app:weixin-diacritic", "app:weixin"]
        );
    }

    #[test]
    fn exact_pinyin_chinese_app_outranks_same_name_latin_folder() {
        let engine = QueryEngine::new(vec![
            Candidate::new(
                "folder:weixin",
                CandidateKind::Folder,
                "WeiXin",
                "/downloads/sync/pictures/WeiXin",
            ),
            Candidate::new("app:weixin", CandidateKind::App, "微信", "/apps/weixin"),
            Candidate::new(
                "folder:yinyue",
                CandidateKind::Folder,
                "YinYue",
                "/docs/YinYue",
            ),
            Candidate::new("app:yinyue", CandidateKind::App, "音乐", "/apps/yinyue"),
            Candidate::new(
                "app:chatgpt",
                CandidateKind::App,
                "ChatGPT",
                "/apps/chatgpt",
            ),
            Candidate::new("folder:cha", CandidateKind::Folder, "茶", "/docs/茶"),
        ]);

        let weixin_ids: Vec<String> = engine
            .search_scored("weixin", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(weixin_ids, ["app:weixin", "folder:weixin"]);

        let music_ids: Vec<String> = engine
            .search_scored("yinyue", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(music_ids, ["app:yinyue", "folder:yinyue"]);

        // Single-Han folders must not displace English app prefixes.
        let cha_ids: Vec<String> = engine
            .search_scored("cha", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(cha_ids.first().map(String::as_str), Some("app:chatgpt"));
    }

    #[test]
    fn pinyin_does_not_leak_into_non_letter_queries() {
        let engine = QueryEngine::new(vec![Candidate::new(
            "app:weixin",
            CandidateKind::App,
            "微信",
            "/apps/weixin",
        )]);

        // The Han query still works through the direct title match, and
        // digit or non-letter queries never take the pinyin path.
        assert_eq!(engine.search_scored("微信", 10).len(), 1);
        assert!(engine.search_scored("wx1", 10).is_empty());
        assert!(engine.search_scored("qq", 10).is_empty());
    }

    #[test]
    fn pinyin_handles_u_umlaut_and_prefixed_han_titles() {
        let engine = QueryEngine::new(vec![
            Candidate::new(
                "folder:lvyou",
                CandidateKind::Folder,
                "旅游攻略",
                "/docs/旅游攻略",
            ),
            Candidate::new(
                "file:report",
                CandidateKind::File,
                "2026年报.pdf",
                "/docs/2026年报.pdf",
            ),
        ]);

        for query in ["lvyou", "luyou", "lüyou"] {
            let ids: Vec<String> = engine
                .search_scored(query, 10)
                .into_iter()
                .map(|(candidate, _)| candidate.id.to_string())
                .collect();
            assert_eq!(ids, ["folder:lvyou"], "query {query}");
        }

        for query in ["nianbao", "nb"] {
            let ids: Vec<String> = engine
                .search_scored(query, 10)
                .into_iter()
                .map(|(candidate, _)| candidate.id.to_string())
                .collect();
            assert_eq!(ids, ["file:report"], "query {query}");
        }
        assert!(engine.search_scored("nianbaop", 10).is_empty());
    }

    #[test]
    fn pinyin_reaches_mid_title_words_below_prefix_matches() {
        let engine = QueryEngine::new(vec![
            Candidate::new("app:weixin", CandidateKind::App, "微信", "/apps/weixin"),
            Candidate::new("app:weread", CandidateKind::App, "微信读书", "/apps/weread"),
            Candidate::new("app:wecom", CandidateKind::App, "企业微信", "/apps/wecom"),
            Candidate::new(
                "app:netease",
                CandidateKind::App,
                "网易云音乐",
                "/apps/netease",
            ),
        ]);

        let ids: Vec<String> = engine
            .search_scored("weixin", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(ids, ["app:weixin", "app:weread", "app:wecom"]);

        let music_ids: Vec<String> = engine
            .search_scored("yinyue", 10)
            .into_iter()
            .map(|(candidate, _)| candidate.id.to_string())
            .collect();
        assert_eq!(music_ids, ["app:netease"]);
    }

    #[test]
    fn pinyin_initials_and_short_prefixes_do_not_bury_latin_apps_or_files() {
        let engine = QueryEngine::new(vec![
            Candidate::new("app:wt", CandidateKind::App, "Windows Terminal", "/apps/wt"),
            Candidate::new(
                "app:gc",
                CandidateKind::App,
                "Google Chrome",
                "/apps/chrome",
            ),
            Candidate::new(
                "file:readme",
                CandidateKind::File,
                "README.md",
                "/docs/README.md",
            ),
            Candidate::new(
                "file:deploy",
                CandidateKind::File,
                "deploy.sh",
                "/scripts/deploy.sh",
            ),
            Candidate::new("folder:wt", CandidateKind::Folder, "文档", "/docs/文档"),
            Candidate::new("file:wt", CandidateKind::File, "问题.txt", "/docs/问题.txt"),
            Candidate::new("folder:gc", CandidateKind::Folder, "工程", "/docs/工程"),
            Candidate::new("folder:md", CandidateKind::Folder, "名单", "/docs/名单"),
            Candidate::new(
                "file:sh",
                CandidateKind::File,
                "时间表.xlsx",
                "/docs/时间表.xlsx",
            ),
        ]);

        for (query, expected_first) in [
            ("wt", "app:wt"),
            ("gc", "app:gc"),
            ("md", "file:readme"),
            ("sh", "file:deploy"),
        ] {
            let ids: Vec<String> = engine
                .search_scored(query, 10)
                .into_iter()
                .map(|(candidate, _)| candidate.id.to_string())
                .collect();
            assert_eq!(
                ids.first().map(String::as_str),
                Some(expected_first),
                "query {query}: {ids:?}"
            );
        }
    }
}
