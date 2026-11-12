//! Reading the top result pages. The built-in reader fetches each page from this computer with
//! `web_fetch`'s checks; Firecrawl, Tavily Extract and Serper Scrape receive the page address and
//! answer with its text. A page a service cannot read is read directly with the time left, and a
//! page nothing could read keeps the provider's snippet.

use super::{send, unreadable, Call, PageReader};
use crate::native::web_search::{Scraper, Search, Service};
use futures_util::future::join_all;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::{timeout_at, Instant};

/// The first attempt at every page ends here; all pages are read at the same time.
const PAGE_TIMEOUT: Duration = Duration::from_secs(12);
/// A page a service could not read gets until here to be read directly.
const FALLBACK_TIMEOUT: Duration = Duration::from_secs(18);
const SERVICE_BODY: usize = 4 * 1024 * 1024;

/// The text of each page in `urls`, in order, and notes about a service that failed.
pub(super) async fn read(
    config: &Search,
    scraper: Scraper,
    urls: &[String],
    reader: &PageReader,
) -> (Vec<Option<String>>, Vec<String>) {
    if urls.is_empty() || scraper == Scraper::Off {
        return (vec![None; urls.len()], Vec::new());
    }
    let start = Instant::now();
    let first = start + PAGE_TIMEOUT;
    let last = start + FALLBACK_TIMEOUT;
    if scraper == Scraper::Builtin {
        return (direct_all(reader, urls, first).await, Vec::new());
    }
    let name = scraper
        .service()
        .map(Service::name)
        .unwrap_or("The page reader");
    // The service's answer for each page, or why it had none.
    let answers: Vec<Result<String, String>> = if scraper == Scraper::Tavily {
        match timeout_at(first, tavily_extract(config, urls)).await {
            Ok(Ok(pages)) => pages,
            Ok(Err(error)) => vec![Err(error); urls.len()],
            Err(_) => vec![Err(format!("{name} did not answer in time.")); urls.len()],
        }
    } else {
        join_all(urls.iter().map(|url| async move {
            match timeout_at(first, service_page(config, scraper, url)).await {
                Ok(answer) => answer,
                Err(_) => Err(format!("{name} did not answer in time.")),
            }
        }))
        .await
    };
    let mut failures = 0;
    let mut first_error = None;
    for answer in &answers {
        if let Err(error) = answer {
            failures += 1;
            first_error.get_or_insert_with(|| error.clone());
        }
    }
    let pages = join_all(
        answers
            .into_iter()
            .zip(urls)
            .map(|(answer, url)| async move {
                match answer {
                    Ok(text) => Some(text),
                    Err(_) => direct(reader, url, last).await,
                }
            }),
    )
    .await;
    let mut notes = Vec::new();
    if let Some(error) = first_error {
        notes.push(format!(
            "{name} could not read {failures} of {} pages ({}); they were read directly.",
            urls.len(),
            error.trim_end_matches('.')
        ));
    }
    (pages, notes)
}

/// Once more than half of the pages are read, the others get this long and then keep their snippet.
const STRAGGLER_GRACE: Duration = Duration::from_secs(3);

/// The built-in reader for every page at the same time. One site that never answers used to hold
/// the whole search until the deadline; now the search waits that long only while it has read no
/// more than half of its pages.
async fn direct_all(
    reader: &PageReader,
    urls: &[String],
    deadline: Instant,
) -> Vec<Option<String>> {
    use futures_util::stream::{FuturesUnordered, StreamExt};
    let mut reading: FuturesUnordered<_> = urls
        .iter()
        .enumerate()
        .map(|(index, url)| async move { (index, direct(reader, url, deadline).await) })
        .collect();
    let enough = urls.len() / 2 + 1;
    let mut pages = vec![None; urls.len()];
    let mut read = 0;
    let mut until = deadline;
    while let Ok(Some((index, page))) = timeout_at(until, reading.next()).await {
        if page.is_some() {
            read += 1;
            if read == enough {
                until = until.min(Instant::now() + STRAGGLER_GRACE);
            }
        }
        pages[index] = page;
    }
    pages
}

/// The built-in reader within the deadline. An empty page counts as unread.
async fn direct(reader: &PageReader, url: &str, deadline: Instant) -> Option<String> {
    match timeout_at(deadline, reader(url.to_owned())).await {
        Ok(Ok(text)) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

fn non_empty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// Firecrawl or Serper Scrape: one page per request.
async fn service_page(config: &Search, scraper: Scraper, url: &str) -> Result<String, String> {
    let service = scraper
        .service()
        .ok_or("This page reader calls no service.")?;
    let key = config
        .key(service)
        .ok_or_else(|| format!("{} needs an API key.", service.name()))?
        .to_owned();
    let name = service.name();
    match scraper {
        Scraper::Firecrawl => {
            let text = send(Call {
                service: name,
                url: &config.endpoints.firecrawl_scrape,
                headers: vec![("authorization", format!("Bearer {key}"))],
                body: Some(json!({
                    "url":url,
                    "formats":["markdown"],
                    "onlyMainContent":true,
                    "timeout":10_000
                })),
                accept: "application/json",
                timeout: PAGE_TIMEOUT,
                limit: SERVICE_BODY,
            })
            .await?;
            let value: Value = serde_json::from_str(&text).map_err(|_| unreadable(name))?;
            if value["success"] == false {
                return Err(format!("{name} could not read the page."));
            }
            non_empty(value["data"]["markdown"].as_str())
                .ok_or_else(|| format!("{name} found no text on the page."))
        }
        Scraper::Serper => {
            let text = send(Call {
                service: name,
                url: &config.endpoints.serper_scrape,
                headers: vec![("x-api-key", key)],
                body: Some(json!({"url":url,"includeMarkdown":true})),
                accept: "application/json",
                timeout: PAGE_TIMEOUT,
                limit: SERVICE_BODY,
            })
            .await?;
            let value: Value = serde_json::from_str(&text).map_err(|_| unreadable(name))?;
            non_empty(value["markdown"].as_str())
                .or_else(|| non_empty(value["text"].as_str()))
                .ok_or_else(|| format!("{name} found no text on the page."))
        }
        _ => Err("This page reader calls no service.".into()),
    }
}

/// A URL as Tavily may echo it back: without a trailing slash.
fn url_key(url: &str) -> &str {
    url.trim_end_matches('/')
}

/// Tavily Extract reads every page in one request; each page is matched back by its address.
async fn tavily_extract(
    config: &Search,
    urls: &[String],
) -> Result<Vec<Result<String, String>>, String> {
    let name = Service::Tavily.name();
    let key = config
        .key(Service::Tavily)
        .ok_or("Tavily needs an API key to read pages.")?
        .to_owned();
    let text = send(Call {
        service: name,
        url: &config.endpoints.tavily_extract,
        headers: vec![
            ("x-client-name", "ai-bridge".to_owned()),
            ("authorization", format!("Bearer {key}")),
        ],
        body: Some(json!({"urls":urls,"extract_depth":"basic","format":"markdown"})),
        accept: "application/json",
        timeout: PAGE_TIMEOUT,
        limit: SERVICE_BODY,
    })
    .await?;
    let value: Value = serde_json::from_str(&text).map_err(|_| unreadable(name))?;
    let results = value["results"]
        .as_array()
        .ok_or_else(|| unreadable(name))?;
    Ok(urls
        .iter()
        .map(|url| {
            results
                .iter()
                .find(|result| {
                    result["url"]
                        .as_str()
                        .is_some_and(|found| url_key(found) == url_key(url))
                })
                .and_then(|result| non_empty(result["raw_content"].as_str()))
                .ok_or_else(|| format!("{name} could not read the page."))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader whose pages answer after the given seconds, or never.
    fn slow(pages: &'static [(&'static str, Option<u64>)]) -> Box<PageReader> {
        Box::new(move |url| {
            let wait = pages
                .iter()
                .find(|(known, _)| *known == url)
                .and_then(|(_, wait)| *wait);
            Box::pin(async move {
                match wait {
                    Some(wait) => {
                        tokio::time::sleep(Duration::from_secs(wait)).await;
                        Ok(format!("text of {url}"))
                    }
                    None => std::future::pending().await,
                }
            })
        })
    }

    async fn read_all(pages: &'static [(&'static str, Option<u64>)]) -> (Vec<bool>, Duration) {
        let reader = slow(pages);
        let urls: Vec<String> = pages.iter().map(|(url, _)| (*url).to_owned()).collect();
        let start = Instant::now();
        let read = direct_all(reader.as_ref(), &urls, start + PAGE_TIMEOUT).await;
        (read.iter().map(Option::is_some).collect(), start.elapsed())
    }

    fn about(elapsed: Duration, seconds: u64) -> bool {
        let wanted = Duration::from_secs(seconds);
        elapsed >= wanted && elapsed < wanted + Duration::from_millis(100)
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_never_answers_holds_the_search_only_a_short_while_once_most_are_read() {
        let (read, elapsed) = read_all(&[
            ("a", Some(1)),
            ("b", Some(1)),
            ("c", Some(2)),
            ("d", Some(4)),
            ("e", None),
        ])
        .await;
        // Three of five were in after 2 s. The others had 3 s more: one made it, one did not.
        assert_eq!(read, [true, true, true, true, false]);
        assert!(about(elapsed, 5), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn while_no_more_than_half_are_read_every_page_has_the_whole_time() {
        let (read, elapsed) = read_all(&[
            ("a", Some(1)),
            ("b", Some(11)),
            ("c", None),
            ("d", None),
            ("e", None),
        ])
        .await;
        assert_eq!(read, [true, true, false, false, false]);
        assert!(about(elapsed, PAGE_TIMEOUT.as_secs()), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn pages_that_all_answer_are_waited_for_no_longer_than_the_slowest() {
        let (read, elapsed) = read_all(&[("a", Some(1)), ("b", Some(2)), ("c", Some(1))]).await;
        assert_eq!(read, [true, true, true]);
        assert!(about(elapsed, 2), "{elapsed:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_single_page_has_the_whole_time() {
        let (read, elapsed) = read_all(&[("a", Some(11))]).await;
        assert_eq!(read, [true]);
        assert!(about(elapsed, 11), "{elapsed:?}");
    }
}
