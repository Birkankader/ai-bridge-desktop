//! The text the model reads, in LibreChat's layout: each source with its citation anchor, URL,
//! summary, date and site, then its ranked passages. The passages are the part that grows, so they
//! are bounded: whole passages are kept in relevance order until the budget is spent, the one at
//! the edge is cut when enough room is left, and the rest are left out with a line saying so.
//!
//! An anchor is written as LibreChat writes it, `turn{T}search{I}` with a literal backslash:
//! `T` is this call's turn (unique in the chat) and `I` the source's place in its list.

use super::{capped, Source, Sources};
use crate::native::web_search::{Provider, Search, Service};

/// The whole model text stays under the 32 KiB a tool result shows inline, with the wrapper.
const BUDGET: usize = 28 * 1024;
/// However long the rest, the passages always get at least this much.
const MIN_PASSAGES: usize = 4 * 1024;
/// Room below this is not worth a cut passage.
const MIN_PARTIAL: usize = 200;
/// A provider's snippet as the model reads it, in characters.
const SNIPPET: usize = 1000;

/// The address the wrapper names as where the results came from.
pub(super) fn origin(config: &Search, provider: Provider) -> String {
    let endpoints = &config.endpoints;
    match provider {
        Provider::Serper => endpoints.serper_search.clone(),
        Provider::Exa if config.key(Service::Exa).is_some() => endpoints.exa_search.clone(),
        Provider::Exa => endpoints.exa_mcp.clone(),
        Provider::Parallel => endpoints.parallel_mcp.clone(),
        Provider::Tinyfish if config.key(Service::Tinyfish).is_some() => {
            endpoints.tinyfish_search.clone()
        }
        Provider::Tinyfish => endpoints.tinyfish_mcp.clone(),
        Provider::Firecrawl => endpoints.firecrawl_mcp.clone(),
        Provider::Tavily => endpoints.tavily_search.clone(),
        Provider::Searxng => config.searxng_url.clone().unwrap_or_default(),
    }
}

/// The anchor of one source, exactly as the model is asked to copy it.
pub(super) fn anchor(turn: u64, kind: &str, index: usize) -> String {
    format!("\\ue202turn{turn}{kind}{index}")
}

/// A code fence longer than any run of backticks in the text, so a passage cannot close it.
fn fence(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

/// One source's heading lines, without its passages.
fn heading(source: &Source, index: usize, turn: u64, kind: &str) -> String {
    let label = if kind == "news" { "News" } else { "Search" };
    let title = if source.title.is_empty() {
        "(no title)".to_owned()
    } else {
        format!("\"{}\"", capped(&source.title, 300))
    };
    let mut lines = vec![
        format!("# {label} {index}: {title}"),
        String::new(),
        format!("Anchor: {}", anchor(turn, kind, index)),
        format!("URL: {}", source.url),
    ];
    if !source.snippet.is_empty() {
        lines.push(format!(
            "Summary: {}",
            capped(&source.snippet, SNIPPET).replace('\n', " ")
        ));
    }
    if let Some(date) = &source.published {
        lines.push(format!("Date: {}", capped(date, 100)));
    }
    if !source.attribution.is_empty() {
        lines.push(format!("Source: {}", capped(&source.attribution, 200)));
    }
    lines.join("\n")
}

/// The passages each source keeps within `budget` bytes, walking web results then news, each
/// source's passages in their ranked order. Returns the kept texts and how many were cut or left out.
fn within_budget(sources: &Sources, budget: usize) -> (Vec<Vec<(String, f64)>>, usize) {
    let mut used = 0;
    let mut trimmed = 0;
    let mut kept = Vec::new();
    for source in sources.organic.iter().chain(&sources.news) {
        let mut own = Vec::new();
        for highlight in &source.highlights {
            let text = highlight.text.trim();
            if text.is_empty() {
                continue;
            }
            if used + text.len() <= budget {
                used += text.len();
                own.push((text.to_owned(), highlight.score));
                continue;
            }
            let room = budget.saturating_sub(used);
            if room >= MIN_PARTIAL {
                let mut end = room;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                own.push((format!("{}\n…[truncated]", &text[..end]), highlight.score));
            }
            used = budget;
            trimmed += 1;
        }
        kept.push(own);
    }
    (kept, trimmed)
}

fn section(title: &str) -> String {
    format!("\n=== {title} ===\n")
}

/// The full model text for one search.
pub(super) fn model_text(turn: u64, sources: &Sources) -> String {
    // Everything but the passages, to know what is left for them.
    let headings: Vec<String> = sources
        .organic
        .iter()
        .enumerate()
        .map(|(index, source)| heading(source, index, turn, "search"))
        .chain(
            sources
                .news
                .iter()
                .enumerate()
                .map(|(index, source)| heading(source, index, turn, "news")),
        )
        .collect();
    let extras: Vec<String> = sources
        .extras
        .iter()
        .map(|(title, body)| format!("{}\n{}\n", section(title), capped(body, 3000)))
        .collect();
    let fixed: usize = headings.iter().map(String::len).sum::<usize>()
        + extras.iter().map(String::len).sum::<usize>()
        + 200;
    let budget = BUDGET.saturating_sub(fixed).max(MIN_PASSAGES);
    let (passages, trimmed) = within_budget(sources, budget);

    let mut out = Vec::new();
    let organic = sources.organic.len();
    for (position, heading) in headings.into_iter().enumerate() {
        if position == 0 && organic > 0 {
            out.push(section(&format!("Web Results, Turn {turn}")));
        }
        if position == organic {
            out.push(section(&format!("News Results, Turn {turn}")));
        }
        let mut block = vec![heading];
        let own = &passages[position];
        if own.is_empty() {
            block.push(String::new());
        } else {
            block.push("\n## Highlights\n".to_owned());
            for (number, (text, score)) in own.iter().enumerate() {
                let fence = fence(text);
                block.push(format!(
                    "### Highlight {} [Relevance: {score:.2}]\n\n{fence}text\n{text}\n{fence}\n",
                    number + 1
                ));
                if number + 1 < own.len() {
                    block.push("---\n".to_owned());
                }
            }
        }
        out.push(block.join("\n"));
    }
    out.extend(extras);
    let mut text = out.join("\n").trim().to_owned();
    if trimmed > 0 {
        text.push_str(&format!(
            "\n\n_[{trimmed} additional highlight{} omitted to fit the context budget; the cited sources contain the full content.]_",
            if trimmed == 1 { "" } else { "s" }
        ));
    }
    text
}
