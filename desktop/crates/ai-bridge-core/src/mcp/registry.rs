//! Official MCP Registry client and normaliser.
//!
//! Ports `backend/src/core/features/mcp-registry.ts` and its tests.
//!
//! Source of truth: the community-driven Generic MCP Registry API, hosted at
//! `https://registry.modelcontextprotocol.io/v0/servers`. Only its PUBLIC REST contract is used
//! (no Claude SDK, no undocumented protocol), which honours the project's CLI-equivalence
//! principle: `claude mcp` has no `search` subcommand, so this is a GUI-only capability, and
//! installing what it finds still goes through `claude mcp add-json` (`ADD_MCP_SERVER`). The
//! endpoint is isolated here so a swap to another spec-compatible sub-registry is a one-line change.
//!
//! Each raw entry carries install metadata in `packages[]` (stdio) and `remotes[]` (http/sse). One
//! entry becomes a single `config` ready for `claude mcp add-json`, and the env vars / headers that
//! still need a user-supplied value are listed in `requiredInputs`.

use super::http::{HttpFailure, HttpGet};
use super::types::{object, transport, JsonObject};
use serde_json::Value;
use std::time::Duration;

pub const REGISTRY_BASE: &str = "https://registry.modelcontextprotocol.io/v0/servers";
const PAGE_LIMIT: u32 = 30;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// `searchMcpRegistry(query, cursor)`: search the official registry by name substring. An empty
/// `query` returns the first page unfiltered. Fails on a network error or a non-2xx answer, so the
/// handler can report it.
///
/// The answer is `{ servers, nextCursor }` (`McpRegistrySearchResult`).
pub async fn search_mcp_registry(
    http: &dyn HttpGet,
    base: &str,
    query: &str,
    cursor: Option<&str>,
) -> Result<JsonObject, String> {
    // `new URLSearchParams()`. The serializer is finished before the first await: it is not `Sync`.
    let query_string = {
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        if !query.trim().is_empty() {
            params.append_pair("search", query.trim());
        }
        params.append_pair("limit", &PAGE_LIMIT.to_string());
        if let Some(cursor) = cursor.filter(|cursor| !cursor.is_empty()) {
            params.append_pair("cursor", cursor);
        }
        params.finish()
    };
    let url = format!("{base}?{query_string}");

    let reply = http
        .get(&url, "application/json", true, REQUEST_TIMEOUT)
        .await
        .map_err(failure_message)?;
    if !reply.is_ok() {
        return Err(format!(
            "MCP registry returned HTTP {} {}",
            reply.status, reply.status_text
        ));
    }
    let data: Value = serde_json::from_str(&reply.body).map_err(|error| error.to_string())?;
    let servers: Vec<Value> = data
        .get("servers")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(normalize_registry_server)
                .map(Value::Object)
                .collect()
        })
        .unwrap_or_default();
    let next_cursor = data
        .pointer("/metadata/nextCursor")
        .filter(|cursor| !cursor.is_null())
        .cloned()
        .unwrap_or(Value::Null);
    Ok(object([
        ("servers", Value::Array(servers)),
        ("nextCursor", next_cursor),
    ]))
}

/// What `fetch` threw, as the text the UI showed: Node's `AbortError` ("This operation was
/// aborted") for the timeout, and `TypeError: fetch failed` for everything under the network.
fn failure_message(failure: HttpFailure) -> String {
    match failure {
        HttpFailure::TimedOut => "This operation was aborted".to_owned(),
        HttpFailure::Other(message) if message == "Invalid URL" => message,
        HttpFailure::ConnectionRefused | HttpFailure::HostNotFound | HttpFailure::Other(_) => {
            "fetch failed".to_owned()
        }
    }
}

/// Convert one raw registry entry into a normalised, install-ready summary (`McpRegistryServer`).
/// `None` when the entry has no usable `server` object. A stdio package is preferred over a remote
/// when both are present (local execution is the default CLI users expect from `claude mcp add`).
pub fn normalize_registry_server(entry: &Value) -> Option<JsonObject> {
    let server = entry.get("server")?.as_object()?;
    let mut required_inputs: Vec<String> = Vec::new();
    let config = build_config(server, &mut required_inputs);

    let text = |key: &str| -> Value {
        Value::String(
            server
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        )
    };
    let repository_url = server
        .get("repository")
        .and_then(|repository| repository.get("url"))
        .and_then(Value::as_str)
        .map_or(Value::Null, |url| Value::String(url.to_owned()));
    Some(object([
        ("name", text("name")),
        ("description", text("description")),
        ("version", text("version")),
        ("repositoryUrl", repository_url),
        ("config", config.map_or(Value::Null, Value::Object)),
        (
            "requiredInputs",
            Value::Array(required_inputs.into_iter().map(Value::String).collect()),
        ),
    ]))
}

// --- raw entry -> McpServerConfig -----------------------------------------------------------------

fn build_config(server: &JsonObject, required_inputs: &mut Vec<String>) -> Option<JsonObject> {
    if let Some(package) = first_object(server.get("packages")) {
        return Some(build_stdio_config(package, required_inputs));
    }
    if let Some(remote) = first_object(server.get("remotes")) {
        return Some(build_remote_config(remote, required_inputs));
    }
    None
}

/// `server.packages?.[0]`, when that is an object (a truthy non-object would only fail further down
/// in the Node code).
fn first_object(list: Option<&Value>) -> Option<&JsonObject> {
    list?.as_array()?.first()?.as_object()
}

fn string_field<'a>(object: &'a JsonObject, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn build_stdio_config(package: &JsonObject, required_inputs: &mut Vec<String>) -> JsonObject {
    let command = string_field(package, "runtimeHint")
        .map(str::trim)
        .filter(|hint| !hint.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| default_runtime(string_field(package, "registryType")).to_owned());

    let mut args: Vec<Value> = Vec::new();
    for arg in objects(package.get("runtimeArguments")) {
        push_arg(&mut args, arg);
    }
    if let Some(identifier) = string_field(package, "identifier").filter(|id| !id.is_empty()) {
        args.push(Value::String(identifier.to_owned()));
    }
    for arg in objects(package.get("packageArguments")) {
        push_arg(&mut args, arg);
    }

    let mut env = JsonObject::new();
    for variable in objects(package.get("environmentVariables")) {
        let Some(name) = string_field(variable, "name").filter(|name| !name.is_empty()) else {
            continue;
        };
        if is_truthy(variable.get("isRequired")) {
            // `ev.default ?? ''`
            env.insert(name.to_owned(), or_blank(variable.get("default")));
            required_inputs.push(name.to_owned());
        }
    }

    let mut config = object([
        ("type", Value::String(transport::STDIO.into())),
        ("command", Value::String(command)),
        ("args", Value::Array(args)),
    ]);
    if !env.is_empty() {
        config.insert("env".into(), Value::Object(env));
    }
    config
}

fn build_remote_config(remote: &JsonObject, required_inputs: &mut Vec<String>) -> JsonObject {
    let kind = if string_field(remote, "type") == Some("sse") {
        transport::SSE
    } else {
        transport::HTTP
    };
    let mut headers = JsonObject::new();
    for header in objects(remote.get("headers")) {
        let Some(name) = string_field(header, "name").filter(|name| !name.is_empty()) else {
            continue;
        };
        if is_truthy(header.get("isRequired")) {
            // `h.value ?? ''`
            headers.insert(name.to_owned(), or_blank(header.get("value")));
            required_inputs.push(name.to_owned());
        }
    }
    let mut config = object([
        ("type", Value::String(kind.into())),
        (
            "url",
            Value::String(string_field(remote, "url").unwrap_or("").to_owned()),
        ),
    ]);
    if !headers.is_empty() {
        config.insert("headers".into(), Value::Object(headers));
    }
    config
}

/// `value ?? ''`: the value as it is, unless it is absent or null.
fn or_blank(value: Option<&Value>) -> Value {
    match value {
        None | Some(Value::Null) => Value::String(String::new()),
        Some(other) => other.clone(),
    }
}

/// The object elements of an optional array (anything else in it would only fail in Node).
fn objects(list: Option<&Value>) -> impl Iterator<Item = &JsonObject> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0),
        Some(_) => true,
    }
}

/// Append one CLI argument: named -> `--flag value`, positional -> `value`.
fn push_arg(args: &mut Vec<Value>, arg: &JsonObject) {
    let value = arg.get("value").filter(|value| !value.is_null());
    if string_field(arg, "type") == Some("named") {
        if let Some(name) = string_field(arg, "name").filter(|name| !name.is_empty()) {
            args.push(Value::String(name.to_owned()));
            if let Some(value) = value {
                args.push(Value::String(js_string(value)));
            }
            return;
        }
    }
    if let Some(value) = value {
        args.push(Value::String(js_string(value)));
    }
}

/// `String(value)` for the scalars an argument value can be.
fn js_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// npm -> npx, pypi -> uvx; default to npx for unknown registry types.
fn default_runtime(registry_type: Option<&str>) -> &'static str {
    if registry_type == Some("pypi") {
        "uvx"
    } else {
        "npx"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::http::{HttpReply, ReqwestGet};
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::Mutex;

    // Sample raw entries mirror the real official-registry shape:
    //   GET https://registry.modelcontextprotocol.io/v0/servers
    // Each item is { server: {...}, _meta: {...} }; the installable data lives in packages[]
    // (stdio) and remotes[] (http/sse).

    fn normalized(entry: Value) -> JsonObject {
        normalize_registry_server(&entry).expect("a registry server")
    }

    #[test]
    fn returns_none_when_the_entry_has_no_server_object() {
        assert!(normalize_registry_server(&json!({ "_meta": {} })).is_none());
        assert!(normalize_registry_server(&Value::Null).is_none());
        assert!(normalize_registry_server(&json!("nope")).is_none());
    }

    #[test]
    fn maps_top_level_metadata() {
        let r = normalized(json!({
            "server": {
                "name": "io.github.acme/widget",
                "description": "A widget server",
                "version": "1.2.3",
                "repository": { "url": "https://github.com/acme/widget", "source": "github" },
                "packages": [{ "registryType": "npm", "identifier": "widget-mcp", "transport": { "type": "stdio" } }]
            }
        }));
        assert_eq!(r["name"], "io.github.acme/widget");
        assert_eq!(r["description"], "A widget server");
        assert_eq!(r["version"], "1.2.3");
        assert_eq!(r["repositoryUrl"], "https://github.com/acme/widget");
        let keys: Vec<&str> = r.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "name",
                "description",
                "version",
                "repositoryUrl",
                "config",
                "requiredInputs"
            ]
        );
    }

    #[test]
    fn defaults_missing_description_and_version_to_empty_and_repository_url_to_null() {
        let r = normalized(
            json!({ "server": { "name": "x", "packages": [{ "registryType": "npm", "identifier": "x-mcp" }] } }),
        );
        assert_eq!(r["description"], "");
        assert_eq!(r["version"], "");
        assert_eq!(r["repositoryUrl"], Value::Null);
    }

    #[test]
    fn an_npm_package_builds_command_npx_with_the_runtime_arguments_and_the_identifier() {
        let r = normalized(json!({
            "server": { "name": "n", "packages": [{
                "registryType": "npm", "identifier": "my-mcp-server", "runtimeHint": "npx",
                "transport": { "type": "stdio" },
                "runtimeArguments": [{ "value": "-y", "type": "positional" }]
            }] }
        }));
        assert_eq!(
            r["config"],
            json!({ "type": "stdio", "command": "npx", "args": ["-y", "my-mcp-server"] })
        );
        assert_eq!(r["requiredInputs"], json!([]));
    }

    #[test]
    fn falls_back_to_npx_when_the_runtime_hint_is_absent() {
        let r = normalized(
            json!({ "server": { "name": "n", "packages": [{ "registryType": "npm", "identifier": "pkg" }] } }),
        );
        assert_eq!(r["config"]["command"], "npx");
        assert_eq!(r["config"]["args"], json!(["pkg"]));
    }

    #[test]
    fn uses_uvx_for_pypi_packages() {
        let r = normalized(
            json!({ "server": { "name": "n", "packages": [{ "registryType": "pypi", "identifier": "py-mcp" }] } }),
        );
        assert_eq!(r["config"]["command"], "uvx");
        assert_eq!(r["config"]["args"], json!(["py-mcp"]));
    }

    #[test]
    fn includes_only_required_env_vars_with_blank_values_and_lists_them() {
        let r = normalized(json!({
            "server": { "name": "n", "packages": [{
                "registryType": "npm", "identifier": "pkg",
                "environmentVariables": [
                    { "name": "REQ_KEY", "isRequired": true },
                    { "name": "OPT_KEY" },
                    { "name": "REQ_DEFAULT", "isRequired": true, "default": "x" }
                ]
            }] }
        }));
        assert_eq!(
            r["config"]["env"],
            json!({ "REQ_KEY": "", "REQ_DEFAULT": "x" })
        );
        assert!(r["config"]["env"].get("OPT_KEY").is_none());
        assert_eq!(r["requiredInputs"], json!(["REQ_KEY", "REQ_DEFAULT"]));
    }

    #[test]
    fn appends_package_arguments_after_the_identifier() {
        let r = normalized(json!({
            "server": { "name": "n", "packages": [{
                "registryType": "npm", "identifier": "pkg",
                "runtimeArguments": [{ "value": "-y", "type": "positional" }],
                "packageArguments": [
                    { "type": "named", "name": "--port", "value": "8080" },
                    { "type": "positional", "value": "/data" }
                ]
            }] }
        }));
        // runtime args, then identifier, then package args
        assert_eq!(
            r["config"]["args"],
            json!(["-y", "pkg", "--port", "8080", "/data"])
        );
    }

    #[test]
    fn a_named_argument_without_a_value_is_a_bare_flag_and_a_number_is_stringified() {
        let r = normalized(json!({
            "server": { "name": "n", "packages": [{
                "registryType": "npm", "identifier": "pkg",
                "packageArguments": [
                    { "type": "named", "name": "--verbose" },
                    { "type": "named", "name": "--port", "value": 8080 }
                ]
            }] }
        }));
        assert_eq!(
            r["config"]["args"],
            json!(["pkg", "--verbose", "--port", "8080"])
        );
    }

    #[test]
    fn maps_streamable_http_to_the_http_transport() {
        let r = normalized(
            json!({ "server": { "name": "r", "remotes": [{ "type": "streamable-http", "url": "https://example.com/mcp" }] } }),
        );
        assert_eq!(
            r["config"],
            json!({ "type": "http", "url": "https://example.com/mcp" })
        );
    }

    #[test]
    fn maps_sse_to_the_sse_transport() {
        let r = normalized(
            json!({ "server": { "name": "r", "remotes": [{ "type": "sse", "url": "https://example.com/sse" }] } }),
        );
        assert_eq!(r["config"]["type"], "sse");
        assert_eq!(r["config"]["url"], "https://example.com/sse");
    }

    #[test]
    fn includes_required_headers_with_their_placeholder_values_and_lists_them() {
        let r = normalized(json!({
            "server": { "name": "r", "remotes": [{
                "type": "streamable-http", "url": "https://server.smithery.ai/mcp",
                "headers": [
                    { "name": "Authorization", "value": "Bearer {smithery_api_key}", "isRequired": true },
                    { "name": "X-Optional", "value": "maybe" }
                ]
            }] }
        }));
        assert_eq!(
            r["config"]["headers"],
            json!({ "Authorization": "Bearer {smithery_api_key}" })
        );
        assert!(r["config"]["headers"].get("X-Optional").is_none());
        assert_eq!(r["requiredInputs"], json!(["Authorization"]));
    }

    #[test]
    fn prefers_a_stdio_package_over_a_remote_when_both_are_present() {
        let r = normalized(json!({
            "server": {
                "name": "both",
                "packages": [{ "registryType": "npm", "identifier": "pkg" }],
                "remotes": [{ "type": "streamable-http", "url": "https://example.com/mcp" }]
            }
        }));
        assert_eq!(r["config"]["type"], "stdio");
        assert_eq!(r["config"]["command"], "npx");
    }

    #[test]
    fn config_is_null_when_there_is_neither_a_package_nor_a_remote() {
        let r = normalized(json!({ "server": { "name": "empty" } }));
        assert_eq!(r["config"], Value::Null);
        assert_eq!(r["requiredInputs"], json!([]));
    }

    // --- the search itself, against a scripted GET ------------------------------------------------

    struct Canned {
        reply: Result<HttpReply, HttpFailure>,
        asked: Mutex<Vec<(String, String, bool, Duration)>>,
    }

    impl Canned {
        fn ok(body: &str) -> Self {
            Self::with(Ok(HttpReply {
                status: 200,
                status_text: "OK".into(),
                body: body.into(),
            }))
        }

        fn with(reply: Result<HttpReply, HttpFailure>) -> Self {
            Self {
                reply,
                asked: Mutex::default(),
            }
        }
    }

    #[async_trait]
    impl HttpGet for Canned {
        async fn get(
            &self,
            url: &str,
            accept: &str,
            read_body: bool,
            timeout: Duration,
        ) -> Result<HttpReply, HttpFailure> {
            self.asked
                .lock()
                .unwrap()
                .push((url.into(), accept.into(), read_body, timeout));
            self.reply.clone()
        }
    }

    #[tokio::test]
    async fn the_query_is_trimmed_encoded_and_sent_with_the_page_limit() {
        let http = Canned::ok(r#"{"servers":[]}"#);
        search_mcp_registry(&http, REGISTRY_BASE, "  git hub & co ", Some("cur/sor=1"))
            .await
            .unwrap();
        let asked = http.asked.lock().unwrap();
        assert_eq!(
            asked[0].0,
            format!("{REGISTRY_BASE}?search=git+hub+%26+co&limit=30&cursor=cur%2Fsor%3D1")
        );
        assert_eq!(asked[0].1, "application/json");
        assert!(asked[0].2, "the body is read");
        assert_eq!(asked[0].3, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn an_empty_query_returns_the_first_page_unfiltered() {
        let http = Canned::ok(r#"{"servers":[]}"#);
        search_mcp_registry(&http, REGISTRY_BASE, "   ", None)
            .await
            .unwrap();
        assert_eq!(
            http.asked.lock().unwrap()[0].0,
            format!("{REGISTRY_BASE}?limit=30")
        );
    }

    #[tokio::test]
    async fn the_answer_is_the_normalised_servers_and_the_next_cursor() {
        let http = Canned::ok(
            &json!({
                "servers": [
                    { "server": { "name": "a", "remotes": [{ "type": "sse", "url": "u" }] }, "_meta": {} },
                    { "_meta": {} },
                    "junk",
                    { "server": { "name": "b" } }
                ],
                "metadata": { "nextCursor": "page-2", "count": 4 }
            })
            .to_string(),
        );
        let result = search_mcp_registry(&http, REGISTRY_BASE, "x", None)
            .await
            .unwrap();
        let names: Vec<&str> = result["servers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(result["nextCursor"], "page-2");
        let keys: Vec<&str> = result.keys().map(String::as_str).collect();
        assert_eq!(keys, ["servers", "nextCursor"]);
    }

    #[tokio::test]
    async fn a_missing_servers_list_and_cursor_give_an_empty_page_and_null() {
        let http = Canned::ok("{}");
        let result = search_mcp_registry(&http, REGISTRY_BASE, "", None)
            .await
            .unwrap();
        assert_eq!(
            Value::Object(result),
            json!({ "servers": [], "nextCursor": null })
        );
    }

    #[tokio::test]
    async fn a_non_2xx_answer_is_reported_with_its_status_and_reason() {
        let http = Canned::with(Ok(HttpReply {
            status: 503,
            status_text: "Service Unavailable".into(),
            body: "busy".into(),
        }));
        let error = search_mcp_registry(&http, REGISTRY_BASE, "x", None)
            .await
            .unwrap_err();
        assert_eq!(error, "MCP registry returned HTTP 503 Service Unavailable");
    }

    #[tokio::test]
    async fn the_failures_of_the_network_use_the_words_node_used() {
        for (failure, expected) in [
            (HttpFailure::TimedOut, "This operation was aborted"),
            (HttpFailure::ConnectionRefused, "fetch failed"),
            (HttpFailure::HostNotFound, "fetch failed"),
            (HttpFailure::Other("boom".into()), "fetch failed"),
        ] {
            let http = Canned::with(Err(failure));
            assert_eq!(
                search_mcp_registry(&http, REGISTRY_BASE, "x", None)
                    .await
                    .unwrap_err(),
                expected
            );
        }
    }

    #[tokio::test]
    async fn a_body_that_is_not_json_is_an_error() {
        let http = Canned::ok("<html>");
        assert!(search_mcp_registry(&http, REGISTRY_BASE, "x", None)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn the_real_client_talks_to_a_local_registry() {
        use crate::mcp::http::testing::{serve, Answer};
        use std::sync::Arc;
        let server = serve(Arc::new(|request| {
            Answer::json(
                200,
                "OK",
                &json!({
                    "servers": [{ "server": { "name": request.path } }],
                    "metadata": { "nextCursor": "n" }
                })
                .to_string(),
            )
        }));
        let result = search_mcp_registry(
            &ReqwestGet,
            &format!("{}/v0/servers", server.base),
            "fs",
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            result["servers"][0]["name"],
            "/v0/servers?search=fs&limit=30"
        );
        assert_eq!(result["nextCursor"], "n");
    }
}
