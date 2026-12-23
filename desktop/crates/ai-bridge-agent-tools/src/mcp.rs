//! A stdio MCP server, written by hand: JSON-RPC 2.0, one message per line.
//!
//! Replaces `@modelcontextprotocol/sdk`'s `Server` + `StdioServerTransport` as the Node servers used
//! them (`computer-use/server.ts`, `web/server.ts`): a server that declares only the `tools`
//! capability and answers `initialize`, `ping`, `tools/list` and `tools/call`; `notifications/initialized`
//! and every other notification are accepted and ignored.
//!
//! Behaviour kept from the SDK:
//!
//! * `initialize` echoes the client's protocol version when it is one of the supported ones, else answers
//!   the latest ([`SUPPORTED_PROTOCOL_VERSIONS`] is the SDK 1.29 list), with `capabilities: {tools: {}}`
//!   and the server's name and version.
//! * A tool that fails does not fail the request: the result is `{content: [{type: "text", text: <message>}],
//!   isError: true}`.
//! * An unknown method is the JSON-RPC error `-32601 Method not found`; a malformed `tools/call` is
//!   `-32602 Invalid tools/call request: ...`.
//! * Requests run concurrently, as in the SDK, and answers are written as one line each.
//!
//! Where it is stricter than the SDK, which dropped such lines silently: a line that is not JSON is
//! answered with `-32700 Parse error` (id null) and a JSON object that is not a request with
//! `-32600 Invalid Request`, as the JSON-RPC specification asks.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures_util::FutureExt;
use serde_json::{json, Map, Value};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

pub const LATEST_PROTOCOL_VERSION: &str = "2025-11-25";
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 5] = [
    LATEST_PROTOCOL_VERSION,
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
    "2024-10-07",
];

/// JSON-RPC error codes.
pub mod code {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
}

/// What a server offers: its identity, its tools and what happens when one is called.
#[async_trait]
pub trait ToolServer: Send + Sync + 'static {
    fn name(&self) -> &str;
    fn version(&self) -> &str {
        "1.0.0"
    }
    /// The `tools` of `tools/list`, as MCP tool definitions.
    fn tools(&self) -> Vec<Value>;
    /// Runs one tool. `Ok` is the result's `content`; `Err` is the message of a failure, which the
    /// model reads as the tool's answer (`isError`).
    async fn call(&self, name: &str, arguments: Map<String, Value>) -> Result<Vec<Value>, String>;
    /// Notifications this server sends on its own while it runs, as whole JSON-RPC messages.
    fn notifications(&self) -> Option<mpsc::UnboundedReceiver<Value>> {
        None
    }
}

fn response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Answers one line. `None` for a notification (or a response, which a server never asked for).
pub async fn handle_line(server: &dyn ToolServer, line: &str) -> Option<Value> {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(_) => {
            return Some(error_response(
                Value::Null,
                code::PARSE_ERROR,
                "Parse error",
            ))
        }
    };
    let Some(object) = value.as_object() else {
        return Some(error_response(
            Value::Null,
            code::INVALID_REQUEST,
            "Invalid Request",
        ));
    };
    let id = object
        .get("id")
        .filter(|id| id.is_string() || id.is_number())
        .cloned();
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(error_response(
            id.unwrap_or(Value::Null),
            code::INVALID_REQUEST,
            "Invalid Request",
        ));
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // A result or an error from the client answers a request we never made: nothing to do.
        if id.is_some() && (object.contains_key("result") || object.contains_key("error")) {
            return None;
        }
        return Some(error_response(
            id.unwrap_or(Value::Null),
            code::INVALID_REQUEST,
            "Invalid Request",
        ));
    };
    let Some(id) = id else {
        if object.contains_key("id") {
            return Some(error_response(
                Value::Null,
                code::INVALID_REQUEST,
                "Invalid Request",
            ));
        }
        return None; // a notification
    };
    let params = match object.get("params") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Some(error_response(id, code::INVALID_PARAMS, "Invalid params")),
    };
    Some(handle_request(server, id, method, params).await)
}

async fn handle_request(
    server: &dyn ToolServer,
    id: Value,
    method: &str,
    params: Map<String, Value>,
) -> Value {
    match method {
        "initialize" => {
            let Some(requested) = params.get("protocolVersion").and_then(Value::as_str) else {
                return error_response(
                    id,
                    code::INVALID_PARAMS,
                    "Invalid initialize request: protocolVersion must be a string",
                );
            };
            let version = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                LATEST_PROTOCOL_VERSION
            };
            response(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": server.name(), "version": server.version() },
                }),
            )
        }
        "ping" => response(id, json!({})),
        "tools/list" => response(id, json!({ "tools": server.tools() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return error_response(
                    id,
                    code::INVALID_PARAMS,
                    "Invalid tools/call request: name must be a string",
                );
            };
            let arguments = match params.get("arguments") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(map)) => map.clone(),
                Some(_) => {
                    return error_response(
                        id,
                        code::INVALID_PARAMS,
                        "Invalid tools/call request: arguments must be an object",
                    )
                }
            };
            // A tool that panics (a bug in a driver, a poisoned lock) must answer the call it was
            // given: the task that runs it would end without a word, and the client would wait for
            // an answer that never comes.
            let called = AssertUnwindSafe(server.call(name, arguments))
                .catch_unwind()
                .await;
            let outcome = called.unwrap_or_else(|panic| {
                let said = panic
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Err(format!(
                    "The {name} tool failed unexpectedly{}",
                    if said.is_empty() {
                        ".".to_owned()
                    } else {
                        format!(": {said}")
                    }
                ))
            });
            match outcome {
                Ok(content) => response(id, json!({ "content": content })),
                Err(message) => response(
                    id,
                    json!({ "content": [{ "type": "text", "text": message }], "isError": true }),
                ),
            }
        }
        _ => error_response(id, code::METHOD_NOT_FOUND, "Method not found"),
    }
}

/// Reads lines from `input` until it ends, answering each on `output`. Returns when the input ends,
/// after giving the requests still running `drain` to finish (they are stopped after that).
pub async fn serve<R, W>(
    server: Arc<dyn ToolServer>,
    mut input: R,
    mut output: W,
    drain: Duration,
) -> std::io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            let mut line = serde_json::to_string(&message).unwrap_or_default();
            line.push('\n');
            if output.write_all(line.as_bytes()).await.is_err() || output.flush().await.is_err() {
                break;
            }
        }
    });
    let telling = server.notifications().map(|mut told| {
        let tx = tx.clone();
        tokio::spawn(async move {
            while let Some(message) = told.recv().await {
                if tx.send(message).is_err() {
                    break;
                }
            }
        })
    });
    let mut tasks: JoinSet<()> = JoinSet::new();
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        if input.read_until(b'\n', &mut buffer).await? == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&buffer);
        let line = text.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            continue;
        }
        let line = line.to_string();
        let (server, tx) = (server.clone(), tx.clone());
        tasks.spawn(async move {
            if let Some(answer) = handle_line(&*server, &line).await {
                let _ = tx.send(answer);
            }
        });
    }
    if !drain.is_zero() {
        let _ =
            tokio::time::timeout(drain, async { while tasks.join_next().await.is_some() {} }).await;
    }
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    if let Some(telling) = telling {
        telling.abort();
        let _ = telling.await;
    }
    drop(tx);
    let _ = writer.await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{duplex, AsyncReadExt, BufReader};

    struct Echo;

    #[async_trait]
    impl ToolServer for Echo {
        fn name(&self) -> &str {
            "echo"
        }
        fn tools(&self) -> Vec<Value> {
            vec![
                json!({ "name": "say", "description": "Says it.", "inputSchema": { "type": "object", "properties": {} } }),
            ]
        }
        async fn call(
            &self,
            name: &str,
            arguments: Map<String, Value>,
        ) -> Result<Vec<Value>, String> {
            match name {
                "say" => Ok(vec![
                    json!({ "type": "text", "text": Value::Object(arguments).to_string() }),
                ]),
                "slow" => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Ok(vec![json!({ "type": "text", "text": "slow" })])
                }
                "boom" => panic!("the driver broke"),
                other => Err(format!("Unknown tool: {other}")),
            }
        }
    }

    async fn answer(line: &str) -> Option<Value> {
        handle_line(&Echo, line).await
    }

    #[tokio::test]
    async fn initialize_echoes_a_supported_protocol_version_and_names_the_server() {
        let out = answer(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"c","version":"1"}}}"#)
            .await
            .unwrap();
        assert_eq!(
            out,
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"echo","version":"1.0.0"}}})
        );
        assert_eq!(
            out.to_string(),
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"echo","version":"1.0.0"}}}"#
        );
    }

    #[tokio::test]
    async fn initialize_answers_the_latest_version_for_one_it_does_not_know() {
        let out = answer(r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#).await.unwrap();
        assert_eq!(out["result"]["protocolVersion"], LATEST_PROTOCOL_VERSION);
        assert_eq!(out["id"], "a");
        let bad = answer(r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}"#)
            .await
            .unwrap();
        assert_eq!(bad["error"]["code"], code::INVALID_PARAMS);
    }

    #[tokio::test]
    async fn ping_and_the_tool_list_answer_and_notifications_do_not() {
        assert_eq!(
            answer(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#)
                .await
                .unwrap(),
            json!({"jsonrpc":"2.0","id":3,"result":{}})
        );
        let list = answer(r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#)
            .await
            .unwrap();
        assert_eq!(list["result"]["tools"][0]["name"], "say");
        assert!(
            answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .await
                .is_none()
        );
        assert!(answer(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#
        )
        .await
        .is_none());
        // A client's answer to a request we never made.
        assert!(answer(r#"{"jsonrpc":"2.0","id":9,"result":{}}"#)
            .await
            .is_none());
    }

    #[tokio::test]
    async fn a_tool_call_returns_its_content_and_a_failure_is_an_error_result() {
        let ok = answer(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"say","arguments":{"a":1}}}"#).await.unwrap();
        assert_eq!(
            ok["result"],
            json!({"content":[{"type":"text","text":"{\"a\":1}"}]})
        );
        let missing_args =
            answer(r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"say"}}"#)
                .await
                .unwrap();
        assert_eq!(missing_args["result"]["content"][0]["text"], "{}");
        let unknown = answer(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"nope","arguments":{}}}"#).await.unwrap();
        assert_eq!(
            unknown["result"],
            json!({"content":[{"type":"text","text":"Unknown tool: nope"}],"isError":true})
        );
    }

    // The task a call runs on ends when the call panics; without an answer the client waits for ever.
    #[tokio::test]
    async fn a_tool_that_panics_answers_an_error_and_the_server_goes_on() {
        let panicked =
            answer(r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"boom"}}"#)
                .await
                .unwrap();
        assert_eq!(panicked["id"], 8);
        assert_eq!(panicked["result"]["isError"], true);
        assert_eq!(
            panicked["result"]["content"][0]["text"],
            "The boom tool failed unexpectedly: the driver broke"
        );
        let after = answer(r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"say","arguments":{"a":1}}}"#)
            .await
            .unwrap();
        assert_eq!(after["result"]["content"][0]["text"], "{\"a\":1}");
    }

    #[tokio::test]
    async fn bad_requests_get_json_rpc_errors() {
        let no_name = answer(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{}}"#)
            .await
            .unwrap();
        assert_eq!(no_name["error"]["code"], code::INVALID_PARAMS);
        assert!(no_name["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Invalid tools/call request"));
        let bad_args = answer(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"say","arguments":[1]}}"#).await.unwrap();
        assert_eq!(bad_args["error"]["code"], code::INVALID_PARAMS);
        let unknown = answer(r#"{"jsonrpc":"2.0","id":3,"method":"resources/list"}"#)
            .await
            .unwrap();
        assert_eq!(
            unknown["error"],
            json!({"code":-32601,"message":"Method not found"})
        );
        let parse = answer("{not json").await.unwrap();
        assert_eq!(
            parse,
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
        );
        let invalid = answer(r#"[1,2]"#).await.unwrap();
        assert_eq!(invalid["error"]["code"], code::INVALID_REQUEST);
        let wrong_version = answer(r#"{"jsonrpc":"1.0","id":4,"method":"ping"}"#)
            .await
            .unwrap();
        assert_eq!(
            (
                wrong_version["id"].clone(),
                wrong_version["error"]["code"].clone()
            ),
            (json!(4), json!(code::INVALID_REQUEST))
        );
        let params_not_object =
            answer(r#"{"jsonrpc":"2.0","id":5,"method":"tools/list","params":[1]}"#)
                .await
                .unwrap();
        assert_eq!(params_not_object["error"]["code"], code::INVALID_PARAMS);
        let object_id = answer(r#"{"jsonrpc":"2.0","id":{"x":1},"method":"ping"}"#)
            .await
            .unwrap();
        assert_eq!(object_id["error"]["code"], code::INVALID_REQUEST);
    }

    #[tokio::test]
    async fn serves_lines_over_a_stream_and_ends_when_the_input_does() {
        let (client, server_side) = duplex(64 * 1024);
        let (server_read, server_write) = tokio::io::split(server_side);
        let handle = tokio::spawn(serve(
            Arc::new(Echo),
            BufReader::new(server_read),
            server_write,
            Duration::from_secs(5),
        ));
        let (mut client_read, mut client_write) = tokio::io::split(client);
        client_write
            .write_all(
                concat!(
                    "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-11-25\"}}\r\n",
                    "\n",
                    "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
                    "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"slow\"}}\n",
                    "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n",
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        client_write.shutdown().await.unwrap();
        let mut text = String::new();
        client_read.read_to_string(&mut text).await.unwrap();
        handle.await.unwrap().unwrap();
        let answers: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(answers.len(), 3, "{text}");
        // Concurrent requests: the quick ping is answered before the slow call, each line on its own.
        let ids: Vec<_> = answers.iter().map(|a| a["id"].clone()).collect();
        assert!(ids.contains(&json!(1)) && ids.contains(&json!(2)) && ids.contains(&json!(3)));
        assert_eq!(
            answers.iter().find(|a| a["id"] == 2).unwrap()["result"]["content"][0]["text"],
            "slow"
        );
    }

    #[tokio::test]
    async fn a_request_still_running_when_the_input_ends_is_stopped_after_the_grace() {
        let (client, server_side) = duplex(64 * 1024);
        let (server_read, server_write) = tokio::io::split(server_side);
        let (mut client_read, mut client_write) = tokio::io::split(client);
        client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"slow\"}}\n").await.unwrap();
        client_write.shutdown().await.unwrap();
        // No grace: the call is dropped and nothing is written.
        serve(
            Arc::new(Echo),
            BufReader::new(server_read),
            server_write,
            Duration::ZERO,
        )
        .await
        .unwrap();
        let mut text = String::new();
        client_read.read_to_string(&mut text).await.unwrap();
        assert_eq!(text, "");
    }
}
