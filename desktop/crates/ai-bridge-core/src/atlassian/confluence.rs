//! Confluence Data Center: the page a changelog goes under, and the page of one release.
//!
//! The documented REST API (`/rest/api/content`, `/rest/api/space`) with a personal access token,
//! sent only to the saved server. A page is written only by [`publish`], which the user's click on
//! **Send** reaches and nothing else.

use super::{client, Server};
use serde_json::{json, Value};

/// What the address the user pasted names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRef {
    Id(String),
    Title { space: String, title: String },
    Space(String),
}

fn decoded(segment: &str, plus_is_space: bool) -> String {
    let segment = if plus_is_space {
        segment.replace('+', "%20")
    } else {
        segment.to_owned()
    };
    let pair = format!("x={}", segment.replace('+', "%2B").replace('&', "%26"));
    url::form_urlencoded::parse(pair.as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

fn page_id(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= 19 && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.to_owned())
}

/// The page id behind a short link (`/x/AbCd`, what **Share** copies): the number's bytes, lowest
/// first, in Base64 without its trailing `A`s, `/` written as `-` and `+` as `_`.
fn short_link(code: &str) -> Option<String> {
    use base64::Engine;
    let mut code: String = code
        .chars()
        .map(|c| match c {
            '-' => '/',
            '_' => '+',
            other => other,
        })
        .collect();
    if code.is_empty() || code.len() > 11 {
        return None;
    }
    while code.len() < 12 {
        code.push('A');
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(code)
        .ok()?;
    let id = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
    (id > 0).then(|| id.to_string())
}

/// Read an address of the connected server, as the browser shows it or as **Share** copies it.
pub fn page_ref(base: &str, address: &str) -> Result<PageRef, String> {
    const UNKNOWN: &str = "That is not the address of a Confluence page or space. Open the page in the browser and copy its address.";
    let address = address.trim();
    if let Some(id) = page_id(address) {
        return Ok(PageRef::Id(id));
    }
    let url = url::Url::parse(address).map_err(|_| UNKNOWN)?;
    let server = url::Url::parse(base).map_err(|_| UNKNOWN)?;
    if url.host_str() != server.host_str()
        || url.port_or_known_default() != server.port_or_known_default()
    {
        return Err(format!(
            "That address is not on your Confluence server ({}).",
            server.host_str().unwrap_or_default()
        ));
    }
    let query = |key: &str| {
        url.query_pairs()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    };
    if let Some(id) = query("pageId").as_deref().and_then(page_id) {
        return Ok(PageRef::Id(id));
    }
    if let (Some(space), Some(title)) = (query("spaceKey"), query("title")) {
        return Ok(PageRef::Title { space, title });
    }
    let path = url
        .path()
        .strip_prefix(server.path().trim_end_matches('/'))
        .unwrap_or(url.path());
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        ["spaces", _, "pages", id, ..] => page_id(id).map(PageRef::Id).ok_or(UNKNOWN.to_owned()),
        ["display", space, title, ..] => Ok(PageRef::Title {
            space: decoded(space, false),
            title: decoded(title, true),
        }),
        ["spaces", space] | ["spaces", space, "overview"] | ["display", space] => {
            Ok(PageRef::Space(decoded(space, false)))
        }
        ["x", code] => short_link(&decoded(code, false))
            .map(PageRef::Id)
            .ok_or(UNKNOWN.to_owned()),
        _ => Err(UNKNOWN.to_owned()),
    }
}

/// The address a person opens: `_links.webui` on the server the user connected.
fn page_url(server: &Server, page: &Value) -> String {
    match page["_links"]["webui"].as_str() {
        Some(path) if path.starts_with('/') => format!("{}{path}", server.base),
        _ => format!(
            "{}/pages/viewpage.action?pageId={}",
            server.base,
            page["id"].as_str().unwrap_or_default()
        ),
    }
}

/// The page an address names, as the changelog keeps it: `{ id, title, space, url }`. A space
/// stands for its home page.
pub async fn resolve(server: &Server, address: &str) -> Result<Value, String> {
    const GONE: &str = "Confluence has no such page, or the token may not see it.";
    let page = match page_ref(&server.base, address)? {
        PageRef::Id(id) => {
            client::find(server, &format!("/rest/api/content/{id}?expand=space"))
                .await?
                .ok_or(GONE)?
                .body
        }
        PageRef::Title { space, title } => client::get(
            server,
            &format!(
                "/rest/api/content?type=page&spaceKey={}&title={}&expand=space",
                client::query_value(&space),
                client::query_value(&title)
            ),
        )
        .await?
        .body["results"]
            .get(0)
            .cloned()
            .unwrap_or_default(),
        PageRef::Space(space) => {
            let found = client::find(
                server,
                &format!(
                    "/rest/api/space/{}?expand=homepage",
                    client::query_value(&space)
                ),
            )
            .await?
            .ok_or(GONE)?
            .body;
            let mut home = found["homepage"].clone();
            if home.is_object() {
                home["space"] = json!({ "key": found["key"] });
            }
            home
        }
    };
    let id = page["id"].as_str().and_then(page_id).ok_or(GONE)?;
    Ok(json!({
        "id": id,
        "title": page["title"].as_str().unwrap_or(&id),
        "space": page["space"]["key"].as_str().ok_or("Confluence did not say which space the page is in.")?,
        "url": page_url(server, &page),
    }))
}

/// Write one page: the page `existing` again when it is still there, else a new one under `parent`
/// (as [`resolve`] gave it). `body` is Confluence's storage format. → `{ id, title, url }`.
pub async fn publish(
    server: &Server,
    parent: &Value,
    title: &str,
    body: &str,
    existing: Option<&str>,
) -> Result<Value, String> {
    let storage = json!({"storage":{"value":body,"representation":"storage"}});
    if let Some(id) = existing.and_then(page_id) {
        let path = format!("/rest/api/content/{id}");
        // A page the user deleted meanwhile is made anew below.
        if let Some(now) = client::find(server, &format!("{path}?expand=version")).await? {
            let version = now.body["version"]["number"].as_u64().unwrap_or(0);
            let page = client::put(
                server,
                &path,
                &json!({
                    "id": id, "type": "page", "title": title, "body": storage,
                    // Confluence refuses the write (409) when somebody saved the page in between.
                    "version": {"number": version + 1},
                }),
            )
            .await?
            .body;
            return written(server, &page, title);
        }
    }
    let page = client::post(
        server,
        "/rest/api/content",
        &json!({
            "type": "page", "title": title, "body": storage,
            "space": {"key": parent["space"]},
            "ancestors": [{"id": parent["id"]}],
        }),
    )
    .await?
    .body;
    written(server, &page, title)
}

fn written(server: &Server, page: &Value, title: &str) -> Result<Value, String> {
    let id = page["id"]
        .as_str()
        .ok_or("Confluence took the page but did not say where it is. Look for it there before you send again.")?;
    Ok(json!({
        "id": id,
        "title": page["title"].as_str().unwrap_or(title),
        "url": page_url(server, page),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "https://wiki.example.com/confluence";

    fn read(path: &str) -> Result<PageRef, String> {
        page_ref(BASE, &format!("{BASE}{path}"))
    }

    #[test]
    fn a_page_is_read_from_every_address_confluence_shows() {
        let id = |id: &str| Ok(PageRef::Id(id.into()));
        assert_eq!(read("/pages/viewpage.action?pageId=98765"), id("98765"));
        assert_eq!(read("/spaces/DOC/pages/98765/Release+notes"), id("98765"));
        assert_eq!(page_ref(BASE, " 98765 "), id("98765"));
        assert_eq!(
            read("/display/DOC/S%C3%BCr%C3%BCm+notlar%C4%B1+A%2BB"),
            Ok(PageRef::Title {
                space: "DOC".into(),
                title: "Sürüm notları A+B".into()
            })
        );
        assert_eq!(
            read("/pages/viewpage.action?spaceKey=DOC&title=Release+notes"),
            Ok(PageRef::Title {
                space: "DOC".into(),
                title: "Release notes".into()
            })
        );
        for home in ["/display/DOC", "/spaces/DOC", "/spaces/DOC/overview"] {
            assert_eq!(read(home), Ok(PageRef::Space("DOC".into())), "{home}");
        }
    }

    #[test]
    fn a_short_link_is_the_page_id_in_base64() {
        // 98765 is 0x000181CD: CD 81 01 00 …, which is `zYEB` and then only `A`s.
        assert_eq!(read("/x/zYEB"), Ok(PageRef::Id("98765".into())));
        assert!(read("/x/").is_err());
    }

    #[test]
    fn another_server_or_another_kind_of_page_is_refused() {
        assert!(page_ref(BASE, "https://other.example.com/display/DOC/X")
            .unwrap_err()
            .contains("wiki.example.com"));
        for bad in ["/dashboard.action", "/spaces/DOC/pages/abc/T"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert!(page_ref(BASE, "Release notes").is_err());
    }
}
