//! Lightweight local BM25 + field-weighted retrieval for dynamic skill and MCP
//! tool activation (RAG-MCP / ScaleMCP TDWA / MCP-Zero pattern, zero external DB).

use std::collections::{HashMap, HashSet};

const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;
const TITLE_WEIGHT: f64 = 3.0;
const TAGS_WEIGHT: f64 = 2.0;
const BODY_WEIGHT: f64 = 1.0;

const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "do", "for", "from", "has", "have",
    "how", "if", "in", "into", "is", "it", "its", "me", "my", "no", "not", "of", "on", "or",
    "our", "so", "that", "the", "their", "them", "then", "there", "these", "this", "to", "up",
    "us", "use", "using", "was", "we", "what", "when", "where", "which", "who", "will", "with",
    "you", "your",
];

/// Generic chat/CRUD terms that should not trigger passive Turn-1 MCP tool
/// auto-attachment on their own (explicit `search_mcp_tools` keeps full recall).
const PASSIVE_GENERIC_WORDS: &[&str] = &[
    "about", "active", "actual", "add", "all", "approx", "base", "breakdown", "byte", "bytes",
    "char", "chars", "check", "clear", "close", "complete", "content", "contents", "context",
    "contributor", "count", "create", "current", "data", "delete", "edit", "exact", "fetch",
    "file", "files", "find", "full", "get", "give", "global", "help", "info", "input", "inspect",
    "instruction", "instructions", "inventory", "item", "items", "last", "line", "lines", "list",
    "load", "look", "make", "map", "measure", "message", "messages", "mode", "name", "names",
    "native", "new", "next", "open", "output", "part", "path", "print", "prompt", "query",
    "read", "received", "remove", "report", "result", "results", "return", "run", "save",
    "search", "section", "sections", "see", "select", "send", "session", "set", "share", "show",
    "size", "start", "state", "status", "stop", "summary", "system", "take", "task", "tell",
    "text", "time", "token", "tokens", "tool", "tools", "total", "turn", "type", "update",
    "user", "value", "values", "view", "wait", "word", "words", "work", "write",
];

/// Strip generic conversational and CRUD terms from a user prompt before
/// passive Turn-1 MCP tool matching so unrelated prompts do not pull in
/// false-positive schemas on incidental words like "list", "get", or "message".
pub fn filter_passive_query(query: &str) -> String {
    tokenize(query)
        .into_iter()
        .filter(|tok| !PASSIVE_GENERIC_WORDS.contains(&tok.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, Clone)]
pub struct RetrievalDoc<'a> {
    pub title: &'a str,
    pub tags: &'a str,
    pub body: &'a str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankedMatch {
    pub index: usize,
    pub score: f64,
}

/// Tokenize identifiers and prose: splits camelCase, snake_case, kebab-case,
/// paths, and punctuation into lowercase alphanumeric terms, dropping stop words.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut prev_is_lower = false;

    let flush = |buf: &mut String, out: &mut Vec<String>| {
        if buf.len() >= 2 {
            let lower = buf.to_lowercase();
            if !STOP_WORDS.contains(&lower.as_str()) {
                out.push(lower);
            }
        }
        buf.clear();
    };

    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            // Split camelCase boundaries (e.g., getIssue -> get + issue).
            if prev_is_lower && ch.is_ascii_uppercase() && !current.is_empty() {
                flush(&mut current, &mut tokens);
            }
            prev_is_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
            current.push(ch);
        } else {
            flush(&mut current, &mut tokens);
            prev_is_lower = false;
        }
    }
    flush(&mut current, &mut tokens);
    tokens
}

fn normalize_identifier(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn prefix_stem_match(a: &str, b: &str) -> bool {
    let min_len = a.len().min(b.len());
    min_len >= 4 && (a.starts_with(b) || b.starts_with(a))
}

/// Rank `docs` against `query` using field-weighted BM25 + exact-identifier
/// boost + 4-char prefix stem fallback. Returns at most `top_k` positive-scoring
/// matches sorted descending by score.
pub fn rank_documents(query: &str, docs: &[RetrievalDoc<'_>], top_k: usize) -> Vec<RankedMatch> {
    if docs.is_empty() || top_k == 0 {
        return Vec::new();
    }
    let query_tokens = tokenize(query);
    if query_tokens.is_empty() {
        return Vec::new();
    }
    let query_norm = normalize_identifier(query);
    let unique_query: Vec<&str> = {
        let mut seen = HashSet::new();
        query_tokens
            .iter()
            .filter(|t| seen.insert(t.as_str()))
            .map(String::as_str)
            .collect()
    };

    let n = docs.len() as f64;
    let mut doc_term_weights: Vec<HashMap<String, f64>> = Vec::with_capacity(docs.len());
    let mut doc_lengths: Vec<f64> = Vec::with_capacity(docs.len());
    let mut df: HashMap<String, usize> = HashMap::new();

    for doc in docs {
        let mut weights: HashMap<String, f64> = HashMap::new();
        let mut total_len = 0.0;
        for (text, field_w) in [
            (doc.title, TITLE_WEIGHT),
            (doc.tags, TAGS_WEIGHT),
            (doc.body, BODY_WEIGHT),
        ] {
            for tok in tokenize(text) {
                *weights.entry(tok).or_insert(0.0) += field_w;
                total_len += field_w;
            }
        }
        for term in weights.keys() {
            *df.entry(term.clone()).or_insert(0) += 1;
        }
        doc_term_weights.push(weights);
        doc_lengths.push(total_len.max(1.0));
    }

    let avg_dl = (doc_lengths.iter().sum::<f64>() / n).max(1.0);
    let mut results: Vec<RankedMatch> = Vec::new();

    for (idx, doc) in docs.iter().enumerate() {
        let weights = &doc_term_weights[idx];
        let dl = doc_lengths[idx];
        let mut score = 0.0;

        for &qt in &unique_query {
            if let Some(&tf) = weights.get(qt) {
                let doc_freq = df.get(qt).copied().unwrap_or(1) as f64;
                let idf = (1.0 + (n - doc_freq + 0.5) / (doc_freq + 0.5)).ln();
                let denom = tf + BM25_K1 * (1.0 - BM25_B + BM25_B * (dl / avg_dl));
                score += idf * ((tf * (BM25_K1 + 1.0)) / denom);
            } else {
                // Lightweight inflection match (e.g., pod/pods, deploy/deployments).
                let mut best_prefix = 0.0_f64;
                for (term, &tf) in weights {
                    if prefix_stem_match(qt, term) {
                        let doc_freq = df.get(term).copied().unwrap_or(1) as f64;
                        let idf = (1.0 + (n - doc_freq + 0.5) / (doc_freq + 0.5)).ln();
                        let denom = tf + BM25_K1 * (1.0 - BM25_B + BM25_B * (dl / avg_dl));
                        let partial = 0.55 * idf * ((tf * (BM25_K1 + 1.0)) / denom);
                        if partial > best_prefix {
                            best_prefix = partial;
                        }
                    }
                }
                score += best_prefix;
            }
        }

        // Exact normalized title/tag mention boost (e.g., user mentions "coop-terminal" or "jira").
        let title_norm = normalize_identifier(doc.title);
        if title_norm.len() >= 3 && query_norm.contains(&title_norm) {
            score += 5.0;
        }
        let tags_norm = normalize_identifier(doc.tags);
        if tags_norm.len() >= 3 && query_norm.contains(&tags_norm) {
            score += 2.5;
        } else {
            // Also boost when a distinct >=4-char tag token (such as a server name like
            // "chrome" or "devtools" in a single-server catalog where IDF approaches 0)
            // matches a query token directly.
            let has_tag_token_match = tokenize(doc.tags)
                .iter()
                .any(|t| t.len() >= 4 && unique_query.contains(&t.as_str()));
            if has_tag_token_match {
                score += 2.0;
            }
        }

        if score > 0.0 {
            results.push(RankedMatch { index: idx, score });
        }
    }

    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.index.cmp(&b.index))
    });
    results.truncate(top_k);
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_splits_camel_snake_kebab_and_drops_stop_words() {
        let toks = tokenize("Use jira_get_issue for coop-terminal in getPodLogs");
        assert!(toks.contains(&"jira".to_string()));
        assert!(toks.contains(&"issue".to_string()));
        assert!(toks.contains(&"coop".to_string()));
        assert!(toks.contains(&"terminal".to_string()));
        assert!(toks.contains(&"pod".to_string()));
        assert!(toks.contains(&"logs".to_string()));
        assert!(!toks.contains(&"use".to_string()));
        assert!(!toks.contains(&"for".to_string()));
    }

    #[test]
    fn rank_documents_prioritizes_title_and_exact_matches_with_prefix_stemming() {
        let docs = vec![
            RetrievalDoc {
                title: "confluence_create_page",
                tags: "atlassian",
                body: "Create a new Confluence wiki page in a space",
            },
            RetrievalDoc {
                title: "jira_get_issue",
                tags: "atlassian",
                body: "Fetch details and comments for a Jira ticket",
            },
            RetrievalDoc {
                title: "coop-terminal",
                tags: "builtin",
                body: "Drive and inspect live TUI applications like k9s pods and vim",
            },
        ];

        let jira = rank_documents("check jira ticket details", &docs, 2);
        assert_eq!(jira[0].index, 1);

        // Inflection match: "pod" matches "pods" in coop-terminal.
        let k9s = rank_documents("inspect pod in k9s", &docs, 2);
        assert_eq!(k9s[0].index, 2);
    }
}
