//! From a read page to the passages the model reads: the text cleaned as LibreChat cleans it, cut
//! into 150-character passages that overlap by 50, ranked against the query (BM25 here, or Jina or
//! Cohere when the user chose one), and the best five widened by about 300 characters on each side
//! to the nearest paragraph, sentence or phrase boundary. Widened passages that overlap are merged.

use super::{capped, send, unreadable, Call};
use crate::native::web_search::{Reranker, Search, Service};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::OnceLock;
use std::time::Duration;

/// How much of one page is cut into passages, in characters.
const MAX_CONTENT: usize = 50_000;
const CHUNK_SIZE: usize = 150;
const CHUNK_OVERLAP: usize = 50;
/// How many passages of one page are kept.
const TOP: usize = 5;
const EXPAND: usize = 300;
const SEPARATOR_EXPAND: usize = 150;
const RERANK_TIMEOUT: Duration = Duration::from_secs(8);
const RERANK_BODY: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::native::tools) struct Highlight {
    pub text: String,
    /// 0 to 1; 0 when the passage was kept by position rather than ranked.
    pub score: f64,
}

/// A page as the ranker reads it: link targets and images removed, whitespace cleaned, capped.
pub(super) fn prepare(page: &str) -> String {
    capped(&clean_text(&strip_links(page)), MAX_CONTENT)
}

/// `[text](target)` keeps its text and `![alt](image)` goes: an address is noise to a ranker and
/// costs the model's context for nothing.
fn strip_links(text: &str) -> String {
    static IMAGE: OnceLock<regex::Regex> = OnceLock::new();
    static LINK: OnceLock<regex::Regex> = OnceLock::new();
    let image = IMAGE.get_or_init(|| {
        regex::Regex::new(r#"!\[[^\]\n]*\]\([^)\s]*(?:\s+"[^"\n]*")?\)"#).expect("literal pattern")
    });
    let link = LINK.get_or_init(|| {
        regex::Regex::new(r#"\[([^\]\n]*)\]\([^)\s]*(?:\s+"[^"\n]*")?\)"#).expect("literal pattern")
    });
    let text = image.replace_all(text, "");
    link.replace_all(&text, "$1").into_owned()
}

/// LibreChat's `cleanText`: one kind of line ending, no backslash before a line break, a single
/// line break for any run of blank space around one, and single spaces.
pub(super) fn clean_text(text: &str) -> String {
    static BACKSLASHES: OnceLock<regex::Regex> = OnceLock::new();
    static NEWLINES: OnceLock<regex::Regex> = OnceLock::new();
    static SPACES: OnceLock<regex::Regex> = OnceLock::new();
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = BACKSLASHES
        .get_or_init(|| regex::Regex::new(r"\\+\n").expect("literal pattern"))
        .replace_all(&text, "\n");
    let text = NEWLINES
        .get_or_init(|| regex::Regex::new(r"[\t ]*\n[\t \n]*").expect("literal pattern"))
        .replace_all(&text, "\n");
    let text = SPACES
        .get_or_init(|| regex::Regex::new(r"[ \t]+").expect("literal pattern"))
        .replace_all(&text, " ");
    text.trim().to_owned()
}

fn chars(text: &str) -> usize {
    text.chars().count()
}

/// The recursive character splitter LibreChat uses (LangChain's): split on the first separator
/// the text contains, merge the pieces back up to the chunk size with the overlap, and split a
/// piece that is still too long on the next separator.
pub(super) fn split(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    split_into(text, &["\n\n", "\n", " ", ""], &mut chunks);
    chunks
}

fn split_into(text: &str, separators: &[&str], out: &mut Vec<String>) {
    let mut separator = "";
    let mut rest: &[&str] = &[];
    for (index, candidate) in separators.iter().enumerate() {
        if candidate.is_empty() {
            break;
        }
        if text.contains(candidate) {
            separator = candidate;
            rest = &separators[index + 1..];
            break;
        }
    }
    let pieces: Vec<&str> = if separator.is_empty() {
        text.char_indices()
            .map(|(index, c)| &text[index..index + c.len_utf8()])
            .collect()
    } else {
        text.split(separator)
            .filter(|piece| !piece.is_empty())
            .collect()
    };
    let mut good: Vec<&str> = Vec::new();
    for piece in pieces {
        if chars(piece) < CHUNK_SIZE {
            good.push(piece);
            continue;
        }
        if !good.is_empty() {
            merge(&good, separator, out);
            good.clear();
        }
        if rest.is_empty() {
            let piece = piece.trim();
            if !piece.is_empty() {
                out.push(piece.to_owned());
            }
        } else {
            split_into(piece, rest, out);
        }
    }
    if !good.is_empty() {
        merge(&good, separator, out);
    }
}

fn merge(pieces: &[&str], separator: &str, out: &mut Vec<String>) {
    let separator_length = chars(separator);
    let mut current: VecDeque<&str> = VecDeque::new();
    let mut total = 0usize;
    let emit = |current: &VecDeque<&str>, out: &mut Vec<String>| {
        let joined = current.iter().copied().collect::<Vec<_>>().join(separator);
        let joined = joined.trim();
        if !joined.is_empty() {
            out.push(joined.to_owned());
        }
    };
    for &piece in pieces {
        let length = chars(piece);
        let joining = if current.is_empty() {
            0
        } else {
            separator_length
        };
        if total + length + joining > CHUNK_SIZE && !current.is_empty() {
            emit(&current, out);
            // Drop pieces from the front until what is left is the overlap and the next piece fits.
            loop {
                let joining = if current.is_empty() {
                    0
                } else {
                    separator_length
                };
                let too_big = total + length + joining > CHUNK_SIZE;
                if current.is_empty() || !(total > CHUNK_OVERLAP || too_big) {
                    break;
                }
                let joined = if current.len() > 1 {
                    separator_length
                } else {
                    0
                };
                let first = current.pop_front().unwrap_or_default();
                total = total.saturating_sub(chars(first) + joined);
            }
        }
        current.push_back(piece);
        if current.len() > 1 {
            total += separator_length;
        }
        total += length;
    }
    if !current.is_empty() {
        emit(&current, out);
    }
}

/// Lower-case words. A Turkish dotted capital I lower-cases to `i` plus a combining dot, which is
/// dropped so `İstanbul` and `istanbul` are one word.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace('\u{307}', "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The words of the query that say what it is about: search operators (`site:`, `-exclude`,
/// `OR`) are not terms.
fn query_terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for part in query.split_whitespace() {
        let part = part.trim_matches('"');
        if part.is_empty() || part.starts_with('-') || part.contains(':') || part == "OR" {
            continue;
        }
        for word in words(part) {
            if !terms.contains(&word) {
                terms.push(word);
            }
        }
    }
    if terms.is_empty() {
        terms = words(query);
        terms.dedup();
    }
    terms
}

/// A word matches a term when it is the term, or, for a term of four or more letters, starts with
/// it: `kitaplar` matches `kitap` and `searches` matches `search`.
fn matches(word: &str, term: &str) -> bool {
    word == term || (term.chars().count() >= 4 && word.starts_with(term))
}

/// The first passages in page order, unscored, as LibreChat ranks without a ranker.
fn by_position(count: usize) -> Vec<(usize, f64)> {
    (0..count.min(TOP)).map(|index| (index, 0.0)).collect()
}

/// BM25 over the passages of one page, scores scaled so the best is 1. With no term found the
/// first passages are kept.
pub(super) fn bm25(query: &str, chunks: &[String]) -> Vec<(usize, f64)> {
    const K1: f64 = 1.2;
    const B: f64 = 0.75;
    let terms = query_terms(query);
    let documents: Vec<Vec<String>> = chunks.iter().map(|chunk| words(chunk)).collect();
    if terms.is_empty() || documents.is_empty() {
        return by_position(chunks.len());
    }
    let count = documents.len() as f64;
    let average = (documents.iter().map(Vec::len).sum::<usize>() as f64 / count).max(1.0);
    let frequency: Vec<Vec<f64>> = documents
        .iter()
        .map(|document| {
            terms
                .iter()
                .map(|term| document.iter().filter(|word| matches(word, term)).count() as f64)
                .collect()
        })
        .collect();
    let idf: Vec<f64> = (0..terms.len())
        .map(|term| {
            let containing = frequency.iter().filter(|row| row[term] > 0.0).count() as f64;
            (1.0 + (count - containing + 0.5) / (containing + 0.5)).ln()
        })
        .collect();
    let mut scored: Vec<(usize, f64)> = documents
        .iter()
        .enumerate()
        .map(|(index, document)| {
            let length = document.len() as f64;
            let score = frequency[index]
                .iter()
                .zip(&idf)
                .map(|(tf, idf)| {
                    idf * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * length / average))
                })
                .sum::<f64>();
            (index, score)
        })
        .filter(|(_, score)| *score > 0.0)
        .collect();
    if scored.is_empty() {
        return by_position(chunks.len());
    }
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.truncate(TOP);
    let best = scored[0].1;
    scored
        .into_iter()
        .map(|(index, score)| (index, score / best))
        .collect()
}

/// The ranking of one page's passages, and why a remote ranker could not give one.
pub(super) async fn rank(
    config: &Search,
    reranker: Reranker,
    query: &str,
    chunks: &[String],
) -> (Vec<(usize, f64)>, Option<String>) {
    match reranker {
        Reranker::Off => (by_position(chunks.len()), None),
        Reranker::Local => (bm25(query, chunks), None),
        Reranker::Jina | Reranker::Cohere => match remote(config, reranker, query, chunks).await {
            Ok(ranking) if !ranking.is_empty() => (ranking, None),
            Ok(_) => (
                bm25(query, chunks),
                Some(format!(
                    "{} returned no ranking.",
                    reranker.service().map_or("The ranker", Service::name)
                )),
            ),
            Err(error) => (bm25(query, chunks), Some(error)),
        },
    }
}

/// Jina's or Cohere's rerank endpoint: `results[]` with `index` and `relevance_score`.
async fn remote(
    config: &Search,
    reranker: Reranker,
    query: &str,
    chunks: &[String],
) -> Result<Vec<(usize, f64)>, String> {
    let service = reranker.service().ok_or("This ranker calls no service.")?;
    let name = service.name();
    let key = config
        .key(service)
        .ok_or_else(|| format!("{name} needs an API key."))?;
    let (url, body) = match reranker {
        Reranker::Jina => (
            &config.endpoints.jina_rerank,
            json!({
                "model":"jina-reranker-v2-base-multilingual",
                "query":query,
                "top_n":TOP,
                "documents":chunks,
                "return_documents":false
            }),
        ),
        _ => (
            &config.endpoints.cohere_rerank,
            json!({"model":"rerank-v3.5","query":query,"top_n":TOP,"documents":chunks}),
        ),
    };
    let text = send(Call {
        service: name,
        url,
        headers: vec![("authorization", format!("Bearer {key}"))],
        body: Some(body),
        accept: "application/json",
        timeout: RERANK_TIMEOUT,
        limit: RERANK_BODY,
    })
    .await?;
    let value: Value = serde_json::from_str(&text).map_err(|_| unreadable(name))?;
    let results = value["results"]
        .as_array()
        .ok_or_else(|| unreadable(name))?;
    let mut ranking: Vec<(usize, f64)> = Vec::new();
    for result in results {
        let (Some(index), Some(score)) =
            (result["index"].as_u64(), result["relevance_score"].as_f64())
        else {
            continue;
        };
        let index = index as usize;
        if index < chunks.len() && !ranking.iter().any(|(known, _)| *known == index) {
            ranking.push((index, score.clamp(0.0, 1.0)));
        }
    }
    ranking.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    ranking.truncate(TOP);
    Ok(ranking)
}

/// LibreChat's boundary patterns, strongest first: paragraph and line breaks and section rules,
/// then sentence ends, semicolons and colons, then commas, spaced dashes and any space.
fn boundaries() -> &'static [Vec<regex::Regex>] {
    static PATTERNS: OnceLock<Vec<Vec<regex::Regex>>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            vec![r"\n\n", r"\n", r"={3,}\s*\n|-{3,}\s*\n"],
            vec![r#"[.!?]["')\]]?\s"#, r";\s", r":\s"],
            vec![r",\s", r"\s-\s", r"\s"],
        ]
        .into_iter()
        .map(|group| {
            group
                .into_iter()
                .map(|pattern| regex::Regex::new(pattern).expect("literal pattern"))
                .collect()
        })
        .collect()
    })
}

/// Where a widened passage starts within `head` (just after the last boundary) or ends within
/// `tail` (at the first boundary, keeping its punctuation). No boundary keeps the plain widening.
fn boundary(text: &str, backward: bool) -> usize {
    for group in boundaries() {
        for pattern in group {
            if backward {
                if let Some(found) = pattern.find_iter(text).last() {
                    return found.end();
                }
            } else if let Some(found) = pattern.find(text) {
                let kept = found
                    .as_str()
                    .chars()
                    .next()
                    .filter(|c| c.is_ascii_punctuation())
                    .map_or(0, char::len_utf8);
                return found.start() + kept;
            }
        }
    }
    if backward {
        text.len()
    } else {
        0
    }
}

/// The byte offset `count` characters before `at`.
fn back(text: &str, at: usize, count: usize) -> usize {
    if count == 0 {
        return at;
    }
    text[..at]
        .char_indices()
        .rev()
        .nth(count - 1)
        .map_or(0, |(index, _)| index)
}

/// The byte offset `count` characters after `at`.
fn forward(text: &str, at: usize, count: usize) -> usize {
    text[at..]
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(index, _)| at + index)
}

/// The ranked passages widened to whole sentences, overlapping ones merged, best first.
pub(super) fn highlights(
    content: &str,
    chunks: &[String],
    ranking: &[(usize, f64)],
) -> Vec<Highlight> {
    let mut ranges: Vec<(usize, usize, f64)> = Vec::new();
    let mut loose: Vec<Highlight> = Vec::new();
    for (index, score) in ranking {
        let Some(chunk) = chunks.get(*index) else {
            continue;
        };
        let Some(start) = content.find(chunk.as_str()) else {
            loose.push(Highlight {
                text: chunk.clone(),
                score: *score,
            });
            continue;
        };
        let end = start + chunk.len();
        let main_start = back(content, start, EXPAND);
        let main_end = forward(content, end, EXPAND);
        let outer_start = back(content, main_start, SEPARATOR_EXPAND);
        let outer_end = forward(content, main_end, SEPARATOR_EXPAND);
        let from = outer_start + boundary(&content[outer_start..main_start], true);
        let to = main_end + boundary(&content[main_end..outer_end], false);
        ranges.push((from.min(start), to.max(end), *score));
    }
    ranges.sort_by(|a, b| a.0.cmp(&b.0));
    let mut merged: Vec<(usize, usize, f64)> = Vec::new();
    for (from, to, score) in ranges {
        match merged.last_mut() {
            Some(last) if from <= last.1 => {
                last.1 = last.1.max(to);
                last.2 = last.2.max(score);
            }
            _ => merged.push((from, to, score)),
        }
    }
    let mut found: Vec<Highlight> = merged
        .into_iter()
        .map(|(from, to, score)| Highlight {
            text: content[from..to].trim().to_owned(),
            score,
        })
        .chain(loose)
        .filter(|highlight| !highlight.text.is_empty())
        .collect();
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    found
}
