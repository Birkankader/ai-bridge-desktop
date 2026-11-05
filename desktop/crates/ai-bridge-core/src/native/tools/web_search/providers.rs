//! The search providers: one request each, the answer read into web results, news results and
//! small extra sections. Each provider's request shape follows its own API and LibreChat's use of
//! it; nothing from the model reaches a header or the address except the query parameters.

use super::{
    capped, host, send, unreadable, web_url, Call, Request, Source, Sources, MAX_NEWS, MAX_RESULTS,
    MAX_TEXT, SEARCH_BODY, SEARCH_TIMEOUT,
};
use crate::native::web_search::{Provider, Search, Service};
use serde_json::{json, Value};

/// One provider's search, and its news search beside it when the model asked for news. A news
/// search that fails leaves the web results and a note.
pub(super) async fn search(
    config: &Search,
    provider: Provider,
    request: &Request,
) -> Result<Sources, String> {
    if let Some(reason) = config.unusable(provider) {
        return Err(reason);
    }
    if !request.news || !has_news(config, provider) {
        return search_one(config, provider, request, false).await;
    }
    let (main, news) = tokio::join!(
        search_one(config, provider, request, false),
        search_one(config, provider, request, true)
    );
    let mut sources = main?;
    match news {
        Ok(found) => {
            // A news search answers with news, or (Tavily, SearXNG, Exa) with plain results that
            // are news; either way they join the stories the main search already had.
            for story in found.news.into_iter().chain(found.organic) {
                if !sources.news.iter().any(|known| known.url == story.url) {
                    sources.news.push(story);
                }
            }
            sources.news.truncate(MAX_NEWS);
        }
        Err(error) => sources
            .notes
            .push(format!("The news search failed: {error}")),
    }
    Ok(sources)
}

/// Exa without a key is its public MCP tool, which has no news category.
fn has_news(config: &Search, provider: Provider) -> bool {
    !(provider == Provider::Exa && config.key(Service::Exa).is_none())
}

async fn post(
    service: &str,
    url: &str,
    headers: Vec<(&'static str, String)>,
    body: Value,
    accept: &'static str,
) -> Result<String, String> {
    send(Call {
        service,
        url,
        headers,
        body: Some(body),
        accept,
        timeout: SEARCH_TIMEOUT,
        limit: SEARCH_BODY,
    })
    .await
}

async fn search_one(
    config: &Search,
    provider: Provider,
    request: &Request,
    news: bool,
) -> Result<Sources, String> {
    let endpoints = &config.endpoints;
    let key = config.key(provider.service()).map(str::to_owned);
    let name = provider.name();
    match provider {
        Provider::Serper => {
            let key = key.ok_or_else(|| config.unusable(provider).unwrap_or_default())?;
            let mut body = json!({"q":request.query,"num":MAX_RESULTS});
            if let Some(date) = request.date {
                body["tbs"] = json!(format!("qdr:{}", date.id()));
            }
            if let Some(country) = &request.country {
                body["gl"] = json!(country);
            }
            let url = if news {
                &endpoints.serper_news
            } else {
                &endpoints.serper_search
            };
            let text = post(
                name,
                url,
                vec![("x-api-key", key)],
                body,
                "application/json",
            )
            .await?;
            parse_serper(&text)
        }
        Provider::Exa => match key {
            Some(key) => {
                let mut body = json!({
                    "query":request.query,
                    "type":"auto",
                    "contents":{"highlights":{"highlightsPerUrl":1}},
                    "numResults":MAX_RESULTS
                });
                if let Some(date) = request.date {
                    body["startPublishedDate"] = json!(crate::time::iso_from_millis(
                        crate::time::now_millis() - date.millis()
                    ));
                }
                if let Some(country) = &request.country {
                    body["userLocation"] = json!(country.to_ascii_uppercase());
                }
                if news {
                    body["category"] = json!("news");
                }
                let text = post(
                    name,
                    &endpoints.exa_search,
                    vec![("x-api-key", key)],
                    body,
                    "application/json",
                )
                .await?;
                parse_exa_search(&text)
            }
            None => {
                let body = json!({
                    "jsonrpc":"2.0",
                    "id":1,
                    "method":"tools/call",
                    "params":{
                        "name":"web_search_exa",
                        "arguments":{"query":request.query,"numResults":MAX_RESULTS}
                    }
                });
                let text = post(
                    name,
                    &endpoints.exa_mcp,
                    Vec::new(),
                    body,
                    "application/json, text/event-stream",
                )
                .await?;
                parse_exa_mcp(&text)
            }
        },
        Provider::Tavily => {
            let mut body = json!({
                "query":request.query,
                "search_depth":"basic",
                "topic":if news { "news" } else { "general" },
                "max_results":MAX_RESULTS
            });
            if let Some(date) = request.date {
                body["time_range"] = json!(date.range_name());
            }
            let mut headers = vec![("x-client-name", "ai-bridge".to_owned())];
            match key {
                Some(key) => headers.push(("authorization", format!("Bearer {key}"))),
                None => headers.push(("x-tavily-access-mode", "keyless".to_owned())),
            }
            let text = post(
                name,
                &endpoints.tavily_search,
                headers,
                body,
                "application/json",
            )
            .await?;
            parse_tavily(&text)
        }
        Provider::Searxng => {
            let base = config
                .searxng_url
                .as_deref()
                .ok_or_else(|| config.unusable(provider).unwrap_or_default())?;
            let url = searxng_search_url(base, request, news)?;
            let headers = key.map(|key| vec![("x-api-key", key)]).unwrap_or_default();
            let text = send(Call {
                service: name,
                url: url.as_str(),
                headers,
                body: None,
                accept: "application/json",
                timeout: SEARCH_TIMEOUT,
                limit: SEARCH_BODY,
            })
            .await
            .map_err(|error| {
                if error.contains("HTTP 403") {
                    format!("{error} SearXNG answers JSON only when json is among search.formats in its settings.yml.")
                } else {
                    error
                }
            })?;
            parse_searxng(&text)
        }
    }
}

/// `<instance>/search?q=…&format=json…`, built by the URL library so the query is encoded.
fn searxng_search_url(base: &str, request: &Request, news: bool) -> Result<url::Url, String> {
    let mut url =
        url::Url::parse(base).map_err(|_| "The SearXNG address is not valid.".to_string())?;
    let path = url.path().trim_end_matches('/').to_owned();
    if !path.ends_with("/search") {
        url.set_path(&format!("{path}/search"));
    }
    {
        let mut pairs = url.query_pairs_mut();
        pairs
            .append_pair("q", &request.query)
            .append_pair("format", "json")
            .append_pair("pageno", "1")
            .append_pair("categories", if news { "news" } else { "general" })
            .append_pair("language", "all");
        if let Some(date) = request.date {
            pairs.append_pair("time_range", date.range_name());
        }
    }
    Ok(url)
}

fn text_of(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A result with a usable URL; the title falls back to the URL and the text is capped.
fn source(
    title: &Value,
    url: &Value,
    snippet: &Value,
    published: &Value,
    attribution: &Value,
) -> Option<Source> {
    let url = web_url(url.as_str()?)?;
    Some(Source {
        title: text_of(title).unwrap_or_else(|| url.clone()),
        snippet: text_of(snippet)
            .map(|text| capped(&text, MAX_TEXT))
            .unwrap_or_default(),
        published: text_of(published),
        attribution: text_of(attribution).unwrap_or_else(|| host(&url)),
        url,
        read: false,
        highlights: Vec::new(),
    })
}

fn json_body(service: &str, body: &str) -> Result<Value, String> {
    serde_json::from_str(body).map_err(|_| unreadable(service))
}

/// Serper's Google results: `organic`, `topStories` and `news`, and the answer box, knowledge
/// graph and related questions as extra sections.
pub(super) fn parse_serper(body: &str) -> Result<Sources, String> {
    let value = json_body("Serper", body)?;
    if !value.is_object() {
        return Err(unreadable("Serper"));
    }
    let list = |key: &str| value[key].as_array().cloned().unwrap_or_default();
    let organic = list("organic")
        .iter()
        .filter_map(|item| {
            source(
                &item["title"],
                &item["link"],
                &item["snippet"],
                &item["date"],
                &item["attribution"],
            )
        })
        .take(MAX_RESULTS)
        .collect();
    let mut news: Vec<Source> = Vec::new();
    for item in list("topStories").iter().chain(list("news").iter()) {
        if let Some(story) = source(
            &item["title"],
            &item["link"],
            &item["snippet"],
            &item["date"],
            &item["source"],
        ) {
            if !news.iter().any(|known| known.url == story.url) {
                news.push(story);
            }
        }
    }
    news.truncate(MAX_NEWS);
    let mut extras = Vec::new();
    let field = |object: &Value, key: &str, label: &str| {
        text_of(&object[key]).map(|text| format!("**{label}:** {}", capped(&text, 600)))
    };
    let answer = &value["answerBox"];
    if answer.is_object() {
        let lines: Vec<String> = [
            field(answer, "title", "Title"),
            field(answer, "answer", "Answer"),
            field(answer, "snippet", "Snippet"),
            field(answer, "link", "Link"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !lines.is_empty() {
            extras.push(("Answer Box".to_owned(), lines.join("\n\n")));
        }
    }
    let graph = &value["knowledgeGraph"];
    if graph.is_object() {
        let mut lines: Vec<String> = [
            field(graph, "title", "Title"),
            field(graph, "type", "Type"),
            field(graph, "description", "Description"),
            field(graph, "descriptionSource", "Description Source"),
            field(graph, "descriptionLink", "Description Link"),
            field(graph, "website", "Website"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if let Some(attributes) = graph["attributes"].as_object() {
            for (name, value) in attributes.iter().take(12) {
                if let Some(value) = text_of(value) {
                    lines.push(format!("**{}:** {}", capped(name, 80), capped(&value, 200)));
                }
            }
        }
        if !lines.is_empty() {
            extras.push(("Knowledge Graph".to_owned(), lines.join("\n\n")));
        }
    }
    let questions: Vec<String> = list("peopleAlsoAsk")
        .iter()
        .take(4)
        .enumerate()
        .filter_map(|(index, item)| {
            let question = text_of(&item["question"])?;
            let mut lines = vec![
                format!("### Question {}:", index + 1),
                format!("\"{}\"", capped(&question, 300)),
            ];
            if let Some(snippet) = text_of(&item["snippet"]) {
                lines.push(format!("Snippet: {}", capped(&snippet, 600)));
            }
            if let Some(link) = item["link"].as_str().and_then(web_url) {
                lines.push(format!("Link: {link}"));
            }
            Some(lines.join("\n\n"))
        })
        .collect();
    if !questions.is_empty() {
        extras.push(("People Also Ask".to_owned(), questions.join("\n\n")));
    }
    Ok(Sources {
        organic,
        news,
        extras,
        notes: Vec::new(),
    })
}

/// The keyed Exa REST answer: `results[]` with an optional `highlights` array.
pub(super) fn parse_exa_search(body: &str) -> Result<Sources, String> {
    let value = json_body("Exa", body)?;
    let results = value["results"]
        .as_array()
        .ok_or_else(|| unreadable("Exa"))?;
    let organic = results
        .iter()
        .filter_map(|result| {
            let snippet = result["highlights"]
                .as_array()
                .and_then(|highlights| {
                    highlights
                        .iter()
                        .find(|text| text.as_str().is_some_and(|text| !text.trim().is_empty()))
                        .cloned()
                })
                .unwrap_or_else(|| result["text"].clone());
            source(
                &result["title"],
                &result["url"],
                &snippet,
                &result["publishedDate"],
                &Value::Null,
            )
        })
        .take(MAX_RESULTS)
        .collect();
    Ok(Sources {
        organic,
        ..Sources::default()
    })
}

/// The Exa MCP answer, whether it is plain JSON or server-sent events with `data:` lines.
fn exa_mcp_text(body: &str) -> Result<String, String> {
    let response = |payload: &str| -> Option<Value> {
        let payload = payload.trim();
        if !payload.starts_with('{') {
            return None;
        }
        serde_json::from_str::<Value>(payload)
            .ok()
            .and_then(|value| value.get("result").cloned())
    };
    let result = response(body)
        .or_else(|| {
            body.lines()
                .filter_map(|line| line.trim_start().strip_prefix("data:"))
                .find_map(response)
        })
        .ok_or_else(|| unreadable("Exa"))?;
    if result["isError"] == true {
        return Err("Exa returned an error.".into());
    }
    result["content"]
        .as_array()
        .and_then(|content| {
            content
                .iter()
                .filter_map(|item| item["text"].as_str())
                .find(|text| !text.trim().is_empty())
                .map(str::to_owned)
        })
        .ok_or_else(|| unreadable("Exa"))
}

fn line_field(block: &str, prefix: &str) -> Option<String> {
    block.lines().find_map(|line| {
        line.strip_prefix(prefix)
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "N/A")
            .map(str::to_owned)
    })
}

/// The `Highlights:` or `Text:` body of one block: the rest of that line and everything after it.
fn block_content(block: &str) -> Option<String> {
    let mut lines = block.lines();
    while let Some(line) = lines.next() {
        let Some(rest) = line
            .strip_prefix("Highlights:")
            .or_else(|| line.strip_prefix("Text:"))
        else {
            continue;
        };
        let mut text = String::from(rest);
        for line in lines {
            text.push('\n');
            text.push_str(line);
        }
        let text = text.trim();
        return (!text.is_empty()).then(|| text.to_owned());
    }
    None
}

/// `Title:`/`URL:`/`Published:`/`Highlights:` blocks separated by `---`. A block with no usable
/// URL is skipped.
pub(super) fn exa_blocks(text: &str) -> Vec<Source> {
    text.split("\n\n---\n\n")
        .filter_map(|block| {
            source(
                &json!(line_field(block, "Title:")),
                &json!(line_field(block, "URL:")),
                &json!(block_content(block)),
                &json!(line_field(block, "Published:")),
                &Value::Null,
            )
        })
        .take(MAX_RESULTS)
        .collect()
}

pub(super) fn parse_exa_mcp(body: &str) -> Result<Sources, String> {
    Ok(Sources {
        organic: exa_blocks(&exa_mcp_text(body)?),
        ..Sources::default()
    })
}

pub(super) fn parse_tavily(body: &str) -> Result<Sources, String> {
    let value = json_body("Tavily", body)?;
    let results = value["results"]
        .as_array()
        .ok_or_else(|| unreadable("Tavily"))?;
    let organic = results
        .iter()
        .filter_map(|result| {
            source(
                &result["title"],
                &result["url"],
                &result["content"],
                &result["published_date"],
                &Value::Null,
            )
        })
        .take(MAX_RESULTS)
        .collect();
    Ok(Sources {
        organic,
        ..Sources::default()
    })
}

pub(super) fn parse_searxng(body: &str) -> Result<Sources, String> {
    let value = json_body("SearXNG", body)?;
    let results = value["results"]
        .as_array()
        .ok_or_else(|| unreadable("SearXNG"))?;
    let organic = results
        .iter()
        .filter_map(|result| {
            source(
                &result["title"],
                &result["url"],
                &result["content"],
                &result["publishedDate"],
                &Value::Null,
            )
        })
        .take(MAX_RESULTS)
        .collect();
    Ok(Sources {
        organic,
        ..Sources::default()
    })
}
