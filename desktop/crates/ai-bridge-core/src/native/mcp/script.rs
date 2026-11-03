//! The script `mcp_script` runs. The language is Rhai, an interpreter written in Rust: a program can
//! reach nothing but what is registered here, and nothing here touches a file, the network or a
//! process. Its only way out is [`ToolRequest`], which the turn answers through the same path as any
//! MCP call, approval included, one at a time.
//!
//! It runs on a thread of its own, because a request waits for the turn while the turn goes on. The
//! limits are the engine's own and hold wherever a program spends its time: operations, time, call
//! depth, and the size of what it builds.
use rhai::{
    packages::{Package, StandardPackage},
    Array, Dynamic, Engine, EvalAltResult, ImmutableString, Map,
};
use serde_json::{json, Map as JsonMap, Value};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

/// Tool calls and catalogue searches of one script.
pub(super) const MAX_CALLS: usize = 32;
/// How long a program may go without a call or an end before the turn stops waiting for it. Its own
/// limits should have ended it long before.
pub(super) const QUIET_LIMIT: Duration = Duration::from_secs(60);
/// The time a script may spend on its own. A call it waits for, with its approval, does not count:
/// the call has its own limits, and a person may take a while to answer.
const COMPUTE_LIMIT: Duration = Duration::from_secs(10);
const MAX_OPERATIONS: u64 = 20_000_000;
const MAX_SOURCE: usize = 64 * 1024;
/// Rhai counts a value with everything inside it, so these bound how deep a program can nest too.
const MAX_STRING: usize = 1024 * 1024;
const MAX_ARRAY: usize = 16 * 1024;
const MAX_MAP: usize = 16 * 1024;
const MAX_CALL_LEVELS: usize = 16;
const MAX_EXPRESSION_DEPTH: usize = 32;
const MAX_LOGS: usize = 64 * 1024;
/// What a program nests is walked recursively when it is copied, printed and dropped. The limits
/// above keep that well inside this, and a thread only commits what it touches.
const STACK: usize = 256 * 1024 * 1024;
/// How deep a value may be to leave the script. JSON readers refuse far less.
const MAX_VALUE_DEPTH: usize = 64;

pub(super) struct ToolRequest {
    pub tool: String,
    pub arguments: Value,
    /// An `Err` is thrown in the script, which may catch it.
    pub reply: oneshot::Sender<Result<Value, String>>,
}

pub(super) struct Outcome {
    pub value: Result<Value, String>,
    pub logs: Vec<String>,
}

pub(super) struct Running {
    pub requests: mpsc::Receiver<ToolRequest>,
    pub finished: oneshot::Receiver<Outcome>,
    /// Ends the program at its next operation. Nothing it does can catch this.
    pub stop: Arc<AtomicBool>,
}

/// Starts a program. `search` answers `search_tools` from the turn's retained catalogue.
pub(super) fn start(
    code: String,
    search: impl Fn(&str, usize) -> Value + Send + 'static,
) -> Result<Running, String> {
    if code.len() > MAX_SOURCE {
        return Err(format!(
            "The script is over the limit of {MAX_SOURCE} bytes."
        ));
    }
    let (requests_tx, requests) = mpsc::channel(1);
    let (finished_tx, finished) = oneshot::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::Builder::new()
        .name("mcp-script".to_owned())
        .stack_size(STACK)
        .spawn(move || {
            let logs = Rc::new(RefCell::new((Vec::new(), 0usize)));
            let shared = logs.clone();
            let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                run(&code, search, requests_tx, stopped, shared)
            }))
            .unwrap_or_else(|_| Err("The script engine failed.".to_owned()));
            let logs = logs.borrow().0.clone();
            let _ = finished_tx.send(Outcome { value, logs });
        })
        .map_err(|error| format!("The script could not start: {error}"))?;
    Ok(Running {
        requests,
        finished,
        stop,
    })
}

fn run(
    code: &str,
    search: impl Fn(&str, usize) -> Value + 'static,
    requests: mpsc::Sender<ToolRequest>,
    stop: Arc<AtomicBool>,
    logs: Rc<RefCell<(Vec<String>, usize)>>,
) -> Result<Value, String> {
    let mut engine = Engine::new_raw();
    engine.register_global_module(StandardPackage::new().as_shared_module());
    engine.disable_symbol("eval");
    // The two things in the standard library that its limits do not hold: one blocks this thread for
    // as long as it is told to, and one builds its result before its size is looked at. Functions
    // registered here go before the package's, also for a call through `Fn("sleep")`.
    engine.register_fn("sleep", |_: i64| -> Result<(), Box<EvalAltResult>> {
        Err("sleep is not available in a script.".into())
    });
    engine.register_fn("sleep", |_: f64| -> Result<(), Box<EvalAltResult>> {
        Err("sleep is not available in a script.".into())
    });
    engine.register_fn(
        "replace",
        |text: &mut ImmutableString, find: &str, with: &str| replace(text, find, with),
    );
    engine.register_fn(
        "replace",
        |text: &mut ImmutableString, find: char, with: &str| {
            replace(text, find.encode_utf8(&mut [0; 4]), with)
        },
    );
    engine.set_max_operations(MAX_OPERATIONS);
    engine.set_max_call_levels(MAX_CALL_LEVELS);
    engine.set_max_expr_depths(MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_DEPTH);
    engine.set_max_string_size(MAX_STRING);
    engine.set_max_array_size(MAX_ARRAY);
    engine.set_max_map_size(MAX_MAP);

    let clock = Rc::new(Clock {
        started: Cell::new(Instant::now()),
        spent: Cell::new(Duration::ZERO),
    });
    {
        let clock = clock.clone();
        let stop = stop.clone();
        engine.on_progress(move |operations| {
            if stop.load(Ordering::SeqCst) {
                return Some("The script was stopped.".into());
            }
            if operations % 1024 == 0 && clock.spent() > COMPUTE_LIMIT {
                return Some("The script ran out of time.".into());
            }
            None
        });
    }
    let log = |logs: &Rc<RefCell<(Vec<String>, usize)>>, text: &str| {
        let mut logs = logs.borrow_mut();
        if logs.1 + text.len() <= MAX_LOGS {
            logs.1 += text.len();
            logs.0.push(text.to_owned());
        }
    };
    {
        let logs = logs.clone();
        engine.on_print(move |text| log(&logs, text));
    }
    {
        let logs = logs.clone();
        engine.on_debug(move |text, _, _| log(&logs, text));
    }

    let calls = Rc::new(Cell::new(0usize));
    let spend = {
        let calls = calls.clone();
        move || -> Result<(), Box<EvalAltResult>> {
            if calls.get() >= MAX_CALLS {
                return Err(format!("A script makes at most {MAX_CALLS} calls.").into());
            }
            calls.set(calls.get() + 1);
            Ok(())
        }
    };
    let run_tool = {
        let spend = spend.clone();
        let clock = clock.clone();
        Rc::new(
            move |tool: &str, arguments: Value| -> Result<Dynamic, Box<EvalAltResult>> {
                spend()?;
                if stop.load(Ordering::SeqCst) {
                    return Err("The script was stopped.".into());
                }
                let (reply, answer) = oneshot::channel();
                clock.pause();
                let sent = requests.blocking_send(ToolRequest {
                    tool: tool.to_owned(),
                    arguments,
                    reply,
                });
                let answered = sent.ok().and_then(|()| answer.blocking_recv().ok());
                clock.resume();
                match answered {
                    Some(Ok(value)) => Ok(dynamic_of(&value)),
                    Some(Err(message)) => Err(message.into()),
                    None => Err("The script was stopped.".into()),
                }
            },
        )
    };
    {
        let run_tool = run_tool.clone();
        engine.register_fn(
            "run_tool",
            move |tool: &str, arguments: Map| -> Result<Dynamic, Box<EvalAltResult>> {
                let arguments = json_of(&Dynamic::from_map(arguments), 0)
                    .map_err(|message| -> Box<EvalAltResult> { message.into() })?;
                run_tool(tool, arguments)
            },
        );
    }
    engine.register_fn(
        "run_tool",
        move |tool: &str| -> Result<Dynamic, Box<EvalAltResult>> { run_tool(tool, json!({})) },
    );
    let search = Rc::new(search);
    {
        let search = search.clone();
        let spend = spend.clone();
        engine.register_fn(
            "search_tools",
            move |query: &str| -> Result<Dynamic, Box<EvalAltResult>> {
                spend()?;
                Ok(dynamic_of(&search(query, 10)))
            },
        );
    }
    engine.register_fn(
        "search_tools",
        move |query: &str, limit: i64| -> Result<Dynamic, Box<EvalAltResult>> {
            spend()?;
            Ok(dynamic_of(&search(query, limit.clamp(1, 50) as usize)))
        },
    );
    engine.register_fn(
        "parse_json",
        |text: &str| -> Result<Dynamic, Box<EvalAltResult>> {
            serde_json::from_str::<Value>(text)
                .map(|value| dynamic_of(&value))
                .map_err(|error| format!("Not valid JSON: {error}").into())
        },
    );

    clock.started.set(Instant::now());
    engine
        .eval::<Dynamic>(code)
        .map_err(|error| error.to_string())
        .and_then(|value| json_of(&value, 0))
}

fn replace(text: &mut ImmutableString, find: &str, with: &str) -> Result<(), Box<EvalAltResult>> {
    let size = text.len() - text.matches(find).count() * find.len()
        + text.matches(find).count() * with.len();
    if size > MAX_STRING {
        return Err("The replaced text would be too long.".into());
    }
    *text = text.replace(find, with).into();
    Ok(())
}

struct Clock {
    started: Cell<Instant>,
    spent: Cell<Duration>,
}
impl Clock {
    fn spent(&self) -> Duration {
        self.spent.get() + self.started.get().elapsed()
    }
    fn pause(&self) {
        self.spent.set(self.spent());
    }
    fn resume(&self) {
        self.started.set(Instant::now());
    }
}

fn dynamic_of(value: &Value) -> Dynamic {
    match value {
        Value::Null => Dynamic::UNIT,
        Value::Bool(value) => (*value).into(),
        Value::Number(number) => match number.as_i64() {
            Some(value) => value.into(),
            None => number.as_f64().unwrap_or(f64::NAN).into(),
        },
        Value::String(value) => value.clone().into(),
        Value::Array(items) => items.iter().map(dynamic_of).collect::<Array>().into(),
        Value::Object(fields) => {
            let mut map = Map::new();
            for (key, value) in fields {
                map.insert(key.as_str().into(), dynamic_of(value));
            }
            map.into()
        }
    }
}

fn json_of(value: &Dynamic, depth: usize) -> Result<Value, String> {
    if depth > MAX_VALUE_DEPTH {
        return Err("The value is nested too deeply.".to_owned());
    }
    if value.is_unit() {
        return Ok(Value::Null);
    }
    if let Ok(value) = value.as_bool() {
        return Ok(json!(value));
    }
    if let Ok(value) = value.as_int() {
        return Ok(json!(value));
    }
    if let Ok(value) = value.as_float() {
        return Ok(json!(value));
    }
    if value.is_string() {
        return Ok(json!(value.clone().into_string().unwrap_or_default()));
    }
    if value.is_array() {
        let items = value.clone().cast::<Array>();
        return items
            .iter()
            .map(|item| json_of(item, depth + 1))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array);
    }
    if value.is_map() {
        let fields = value.clone().cast::<Map>();
        let mut object = JsonMap::new();
        for (key, item) in &fields {
            object.insert(key.to_string(), json_of(item, depth + 1)?);
        }
        return Ok(Value::Object(object));
    }
    Ok(json!(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a program and answers its tool calls with `answer`.
    async fn execute(
        code: &str,
        answer: impl Fn(&ToolRequest) -> Result<Value, String>,
    ) -> (Outcome, Vec<(String, Value)>) {
        let mut running = start(
            code.to_owned(),
            |query, limit| json!([{"name":format!("found/{query}"),"limit":limit}]),
        )
        .unwrap();
        let mut seen = vec![];
        while let Some(request) = running.requests.recv().await {
            let reply = answer(&request);
            seen.push((request.tool.clone(), request.arguments.clone()));
            let _ = request.reply.send(reply);
        }
        (running.finished.await.unwrap(), seen)
    }

    async fn value_of(code: &str) -> Result<Value, String> {
        execute(code, |_| Ok(json!(null))).await.0.value
    }

    #[tokio::test]
    async fn a_program_calls_tools_in_order_and_uses_what_they_return() {
        let (outcome, seen) = execute(
            r#"
                let first = run_tool("s/one", #{ value: 1, nested: #{ list: [1, "two", true, ()] } });
                print("got " + first.count);
                let second = run_tool("s/two", #{ value: first.count + 1 });
                return #{ total: second.count, text: `${first.count}` };
            "#,
            |request| Ok(json!({"count": request.arguments["value"].as_i64().unwrap() * 10})),
        )
        .await;
        assert_eq!(outcome.value.unwrap(), json!({"total":110,"text":"10"}));
        assert_eq!(outcome.logs, vec!["got 10"]);
        assert_eq!(seen[0].0, "s/one");
        assert_eq!(
            seen[0].1,
            json!({"value":1,"nested":{"list":[1,"two",true,null]}})
        );
        assert_eq!(seen[1].1, json!({"value":11}));
    }

    #[tokio::test]
    async fn a_refused_call_is_thrown_and_a_program_may_catch_it() {
        let refuse = |_: &ToolRequest| Err("The user declined this MCP call".to_owned());
        let (outcome, _) = execute(r#"run_tool("s/one")"#, refuse).await;
        assert!(outcome.value.unwrap_err().contains("declined"));
        let (outcome, seen) = execute(
            r#"let said = ""; try { run_tool("s/one") } catch (e) { said = e } said"#,
            refuse,
        )
        .await;
        assert!(outcome.value.unwrap().to_string().contains("declined"));
        assert_eq!(seen.len(), 1);
    }

    #[tokio::test]
    async fn a_program_cannot_make_more_calls_than_the_limit() {
        let (outcome, seen) = execute(
            r#"let n = 0; loop { run_tool("s/one"); n += 1; } n"#,
            |_| Ok(json!(1)),
        )
        .await;
        assert!(outcome.value.unwrap_err().contains("at most"));
        assert_eq!(seen.len(), MAX_CALLS);
    }

    #[tokio::test]
    async fn searches_count_as_calls_and_answer_from_what_they_were_given() {
        assert_eq!(
            value_of(r#"search_tools("files", 99)"#).await.unwrap(),
            json!([{"name":"found/files","limit":50}])
        );
        assert!(value_of(r#"for i in 0..1000 { search_tools("x") }"#)
            .await
            .unwrap_err()
            .contains("at most"));
    }

    #[tokio::test]
    async fn a_program_that_never_ends_is_ended() {
        for code in [
            "loop { }",
            "let n = 0; while true { n += 1; }",
            "fn f(n) { for i in 0..1000000 { n += i; } f(n) } f(0)",
        ] {
            let started = Instant::now();
            let error = value_of(code).await.unwrap_err();
            assert!(
                started.elapsed() < COMPUTE_LIMIT + Duration::from_secs(5),
                "{code}: {:?}",
                started.elapsed()
            );
            assert!(!error.is_empty());
        }
    }

    #[tokio::test]
    async fn a_program_cannot_exhaust_the_stack_or_memory() {
        for code in [
            // Recursion.
            "fn f(n) { f(n + 1) } f(0)",
            // A value nested as deep as it goes, which is copied and dropped recursively.
            "let a = #{}; loop { a = #{ x: a, y: a }; }",
            "let a = []; loop { a = [a, a]; }",
            "let a = #{}; loop { a = #{ x: a }; }",
            // Size.
            r#"let s = "x"; loop { s += s; }"#,
            "let a = [0]; loop { a += a; }",
            "let a = []; a.pad(100000000, 0); a",
        ] {
            assert!(value_of(code).await.is_err(), "{code}");
        }
        assert!(value_of(&"(".repeat(40_000)).await.is_err());
        assert!(start("x".repeat(MAX_SOURCE + 1), |_, _| json!([])).is_err());
    }

    #[tokio::test]
    async fn nothing_in_the_standard_library_outruns_the_limits() {
        let started = Instant::now();
        for code in [
            "sleep(100000)",
            "sleep(100000.0)",
            r#"Fn("sleep").call(100000)"#,
            // A megabyte of matches and a megabyte for each would be a terabyte.
            r#"let s = "x"; s.pad(1000000, "x"); s.replace("x", s); s"#,
            r#"let s = "x"; s.pad(1000000, "x"); s.replace('x', s); s"#,
            r#"let s = "x"; s.pad(1000000, "x"); s.replace("", s); s"#,
        ] {
            assert!(value_of(code).await.is_err(), "{code}");
        }
        assert!(started.elapsed() < COMPUTE_LIMIT);
        assert_eq!(
            value_of(r#"let s = "a-b"; s.replace("-", "+"); s.replace('a', "c"); s"#)
                .await
                .unwrap(),
            json!("c+b")
        );
    }

    /// In a debug build, whose frames are the largest, a program runs out of time long before it
    /// gets this deep, so the value is built here and given to the engine on a thread like a
    /// program's. A quarter of the deepest the limits allow on a quarter of the stack is the same
    /// proof, because printing a value takes time in the square of its depth.
    #[test]
    fn the_stack_holds_the_deepest_value_the_limits_allow() {
        std::thread::Builder::new()
            .stack_size(STACK / 4)
            .spawn(|| {
                let mut value = Dynamic::UNIT;
                for level in 0..(MAX_MAP + MAX_ARRAY) / 4 {
                    value = if level % 2 == 0 {
                        let mut map = Map::new();
                        map.insert("x".into(), value);
                        map.into()
                    } else {
                        vec![value].into()
                    };
                }
                let mut engine = Engine::new_raw();
                engine.register_global_module(StandardPackage::new().as_shared_module());
                engine.set_max_array_size(MAX_ARRAY);
                engine.set_max_map_size(MAX_MAP);
                engine.on_print(|_| {});
                engine.on_debug(|_, _, _| {});
                for code in [
                    "print(a); 1",
                    "debug(a); 1",
                    "a.to_debug().len()",
                    "let b = a; let c = b; 1",
                ] {
                    let mut scope = rhai::Scope::new();
                    scope.push("a", value.clone());
                    engine
                        .eval_with_scope::<i64>(&mut scope, code)
                        .unwrap_or_else(|error| panic!("{code}: {error}"));
                }
                assert!(json_of(&value, 0).unwrap_err().contains("nested"));
                drop(value);
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[tokio::test]
    async fn a_program_cannot_make_a_value_hold_itself() {
        // No closures, so nothing is shared: this builds a copy, as deep as it goes.
        for code in [
            "let a = #{}; a.x = a; a.x.x = a; a",
            "let a = [0]; a[0] = a; a[0][0] = a; a",
        ] {
            assert!(value_of(code).await.is_ok(), "{code}");
        }
        assert!(value_of("let a = 1; let f = || a; f.call()").await.is_err());
    }

    #[tokio::test]
    async fn a_program_has_no_files_network_processes_or_modules() {
        for code in [
            r#"import "fs" as fs;"#,
            r#"eval("1 + 1")"#,
            r#"open("/etc/passwd")"#,
            r#"read_file("/etc/passwd")"#,
            r#"fetch("http://example.invalid")"#,
            r#"http_get("http://example.invalid")"#,
            r#"exec("cmd")"#,
            r#"system("cmd")"#,
            r#"spawn("cmd")"#,
            "env()",
            "timestamp()",
        ] {
            assert!(value_of(code).await.is_err(), "{code}");
        }
    }

    #[tokio::test]
    async fn stopping_ends_a_busy_program_and_one_waiting_for_a_call() {
        let busy = start("loop { }".to_owned(), |_, _| json!([])).unwrap();
        busy.stop.store(true, Ordering::SeqCst);
        assert!(busy.finished.await.unwrap().value.is_err());

        let mut waiting = start(
            r#"try { run_tool("s/one") } catch { } loop { }"#.to_owned(),
            |_, _| json!([]),
        )
        .unwrap();
        let request = waiting.requests.recv().await.unwrap();
        waiting.stop.store(true, Ordering::SeqCst);
        drop(request);
        assert!(waiting.finished.await.unwrap().value.is_err());
    }

    #[tokio::test]
    async fn logs_stay_bounded_and_values_keep_their_shape() {
        let (outcome, _) = execute(
            r#"let line = "x"; line.pad(1000, "x"); for i in 0..1000 { print(line) } 1"#,
            |_| Ok(json!(null)),
        )
        .await;
        assert_eq!(outcome.value.unwrap(), json!(1));
        assert!(outcome.logs.iter().map(String::len).sum::<usize>() <= MAX_LOGS);
        assert_eq!(
            value_of(r#"parse_json("{\"a\":[1,2.5,null,\"b\"]}")"#)
                .await
                .unwrap(),
            json!({"a":[1,2.5,null,"b"]})
        );
        assert!(value_of(r#"parse_json("{")"#).await.is_err());
        assert_eq!(value_of("fn f() { 1 } f()").await.unwrap(), json!(1));
    }
}
