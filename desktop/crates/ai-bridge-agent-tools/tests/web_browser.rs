//! The web tools in a real headless Chrome or Edge (`web-tools.browser.test.ts`).
//!
//! The browser starts with a throwaway profile and opens only pages this test writes to a temp folder (or
//! `data:` pages): no network, nothing of the user's. When the machine has no Chrome, Edge or Chromium
//! the tests skip with a message instead of failing.

use std::time::Duration;

use ai_bridge_agent_tools::web::browser::find_browser;
use ai_bridge_agent_tools::web::{WebTools, WebToolsOptions};
use regex::Regex;
use serde_json::{json, Map, Value};

const DIALOG: &str = r#"<!doctype html><html><head><title>Settings</title><style>
  body { margin: 0; font-family: sans-serif; }
  .card { margin: 40px; padding: 32px; width: 600px; border: 1px solid #dce0e6; background: #fff; }
  .label { display: block; width: 120px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .wide { width: 700px; height: 10px; background: #fde68a; }
  .footer { display: flex; justify-content: flex-end; gap: 12px; }
  button { height: 36px; padding: 0 20px; border: 0; }
  .primary { background: #2563eb; color: #fff; margin-top: 4px; }
</style></head><body><div class="card">
  <span class="label">A label much too long for its box</span>
  <input id="name" placeholder="Name">
  <div class="wide"></div>
  <div class="footer"><button>Cancel</button><button class="primary" id="save" onclick="missing()">Save</button></div>
</div><script>console.warn('old option');</script></body></html>"#;

fn args(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn first_text(content: &[Value]) -> String {
    content[0]["text"].as_str().unwrap_or_default().to_string()
}

fn has_browser() -> bool {
    if find_browser().is_some() {
        return true;
    }
    eprintln!("skipped: no Chrome, Edge or Chromium was found on this computer");
    false
}

fn matches(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).unwrap().is_match(text)
}

#[tokio::test]
async fn describes_a_page_with_its_layout_slips_clicks_types_and_reads_it_back() {
    if !has_browser() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("dialog.html");
    std::fs::write(&file, DIALOG).unwrap();
    let tools = WebTools::new(WebToolsOptions::default());
    let work = async {
        let opened = tools
            .run("open_page", &args(json!({ "url": file.to_string_lossy() })))
            .await
            .unwrap();
        let text = first_text(&opened);
        assert!(text.contains("Page \"Settings\""), "{text}");
        assert!(
            matches(
                r#"button "Cancel" and e\d+ button#save\.primary "Save": top \d+ vs \d+, bottom \d+ vs \d+; styles that differ: margin \(none\) vs 4px 0px 0px"#,
                &text
            ),
            "{text}"
        );
        assert!(
            matches(
                r#"span\.label "A label much too long for its box": content \d+x\d+ is cut off to 120x\d+"#,
                &text
            ),
            "{text}"
        );
        assert!(
            matches(
                r#"div\.wide sticks out of e\d+ div\.card by 67 px on the right"#,
                &text
            ),
            "{text}"
        );
        assert!(text.contains("Console: 0 errors, 1 warning."), "{text}");
        assert!(matches(r"^Loaded in \d+\.\d s \(.+\)\.", &text), "{text}");

        let click = first_text(
            &tools
                .run("page_click", &args(json!({ "target": "#save" })))
                .await
                .unwrap(),
        );
        assert!(
            matches(r#"^Clicked e\d+ button#save\.primary "Save""#, &click),
            "{click}"
        );
        assert!(
            click.contains("ReferenceError: missing is not defined"),
            "{click}"
        );
        assert!(
            click.ends_with("Call page_layout to see the page now."),
            "{click}"
        );

        let typed = first_text(
            &tools
                .run(
                    "page_type",
                    &args(json!({ "target": "#name", "text": "Ada" })),
                )
                .await
                .unwrap(),
        );
        assert!(
            matches(r"^Typed 3 characters into e\d+ input#name\.?", &typed),
            "{typed}"
        );
        let value = first_text(
            &tools
                .run(
                    "page_evaluate",
                    &args(json!({ "expression": "document.querySelector(\"#name\").value" })),
                )
                .await
                .unwrap(),
        );
        assert_eq!(value, "\"Ada\"");
        // Typing replaces what the field holds unless asked not to.
        tools
            .run(
                "page_type",
                &args(json!({ "target": "#name", "text": "Bob" })),
            )
            .await
            .unwrap();
        tools
            .run(
                "page_type",
                &args(json!({ "target": "#name", "text": "by", "clear": false })),
            )
            .await
            .unwrap();
        let value = first_text(
            &tools
                .run(
                    "page_evaluate",
                    &args(json!({ "expression": "document.querySelector(\"#name\").value" })),
                )
                .await
                .unwrap(),
        );
        assert_eq!(value, "\"Bobby\"");

        let shot = tools
            .run("page_screenshot", &args(json!({ "target": ".footer" })))
            .await
            .unwrap();
        assert_eq!(shot[0]["type"], "image");
        assert_eq!(shot[0]["mimeType"], "image/png");
        assert!(
            matches(
                r"^Captured \d+x\d+ at \d+,\d+\.$",
                shot[1]["text"].as_str().unwrap()
            ),
            "{shot:?}"
        );
        let whole = tools
            .run("page_screenshot", &args(json!({ "full_page": true })))
            .await
            .unwrap();
        assert_eq!(whole[1]["text"], "Captured.");

        let evaluated = first_text(
            &tools
                .run(
                    "page_evaluate",
                    &args(json!({ "expression": "({a: [1, 2], b: 'x'})" })),
                )
                .await
                .unwrap(),
        );
        assert_eq!(
            evaluated,
            "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": \"x\"\n}"
        );
        assert_eq!(
            first_text(
                &tools
                    .run("page_evaluate", &args(json!({ "expression": "undefined" })))
                    .await
                    .unwrap()
            ),
            "undefined"
        );
        assert_eq!(
            first_text(
                &tools
                    .run(
                        "page_evaluate",
                        &args(json!({ "expression": "Promise.resolve(7)" }))
                    )
                    .await
                    .unwrap()
            ),
            "7"
        );
        let thrown = tools
            .run("page_evaluate", &args(json!({ "expression": "nope()" })))
            .await
            .unwrap_err();
        assert!(thrown.contains("ReferenceError"), "{thrown}");

        let console = first_text(&tools.run("page_console", &Map::new()).await.unwrap());
        assert!(console.contains("[warn] old option"), "{console}");
        assert!(
            console.contains(
                "[error] ReferenceError: missing is not defined\n    at HTMLButtonElement.onclick"
            ),
            "{console}"
        );

        let layout = first_text(
            &tools
                .run("page_layout", &args(json!({ "target": ".footer" })))
                .await
                .unwrap(),
        );
        assert!(
            matches(
                r#"^Page "Settings" at file:///.+: viewport 1280x800"#,
                &layout
            ),
            "{layout}"
        );
        assert!(layout.contains("div.footer"), "{layout}");
        assert!(
            !layout.contains("span.label"),
            "only the footer was asked for: {layout}"
        );
        let missing = tools
            .run("page_layout", &args(json!({ "target": "#nothing-here" })))
            .await
            .unwrap_err();
        assert!(
            missing.contains("Nothing matches #nothing-here"),
            "{missing}"
        );

        // A smaller viewport on a second open_page, and a page that does not exist.
        let narrow = first_text(
            &tools
                .run(
                    "open_page",
                    &args(json!({ "url": file.to_string_lossy(), "width": 400, "height": 300 })),
                )
                .await
                .unwrap(),
        );
        assert!(narrow.contains("viewport 400x300"), "{narrow}");
        assert!(narrow.contains("scrolls sideways"), "{narrow}");
        let gone = tools
            .run(
                "open_page",
                &args(json!({ "url": dir.path().join("gone.html").to_string_lossy() })),
            )
            .await
            .unwrap_err();
        assert!(gone.contains("There is no file at file:///"), "{gone}");
    };
    let outcome = tokio::time::timeout(Duration::from_secs(120), work).await;
    tools.close().await;
    outcome.expect("the page tools took more than 120 s");
}

#[tokio::test]
async fn draws_a_shader_and_reads_it_back() {
    if !has_browser() {
        return;
    }
    let tools = WebTools::new(WebToolsOptions {
        text_screenshots: true,
        ..Default::default()
    });
    let work = async {
        let circle = "void mainImage(out vec4 c, in vec2 p) { vec2 uv = (p - 0.5 * iResolution.xy) / iResolution.y; c = vec4(length(uv) < 0.25 ? vec3(1.0, 0.4, 0.1) : vec3(0.0), 1.0); }";
        let text = first_text(
            &tools
                .run(
                    "render_shader",
                    &args(json!({ "fragment": circle, "width": 128, "height": 128 })),
                )
                .await
                .unwrap(),
        );
        assert!(text.contains("as a Shadertoy mainImage"), "{text}");
        assert!(
            text.contains("center 64,64 \u{2192} 1.000, 0.400, 0.100, 1.000"),
            "{text}"
        );
        assert!(text.contains("area #FF661A 32,32 64x64"), "{text}");

        let broken = first_text(
            &tools
                .run("render_shader", &args(json!({ "fragment": "void mainImage(out vec4 c, in vec2 p) {\n  vec3 x = vec3(1.0)\n  c = vec4(x, 1.0);\n}" })))
                .await
                .unwrap(),
        );
        assert!(
            broken.starts_with("The shader failed at the fragment stage"),
            "{broken}"
        );
        assert!(broken.contains("line 3:"), "{broken}");
        assert!(broken.contains("(line 2: vec3 x = vec3(1.0))"), "{broken}");

        let nan = first_text(
            &tools
                .run(
                    "render_shader",
                    &args(json!({
                        "fragment": "precision highp float;\nuniform vec2 u_resolution;\nvoid main() { gl_FragColor = vec4(sqrt(gl_FragCoord.x / u_resolution.x - 0.5), 2.0, 0.0, 1.0); }",
                        "width": 16, "height": 16,
                    })),
                )
                .await
                .unwrap(),
        );
        assert!(nan.contains("as GLSL ES 1.00"), "{nan}");
        assert!(nan.contains("g above 1 in 100%"), "{nan}");
        assert!(nan.contains("NaN in 128 pixels (50%)"), "{nan}");

        // A uniform the model sets, and one it leaves.
        let uniforms = first_text(
            &tools
                .run(
                    "render_shader",
                    &args(json!({
                        "fragment": "#version 300 es\nprecision highp float;\nuniform float uGain;\nuniform float uOther;\nout vec4 o;\nvoid main() { o = vec4(uGain, uOther, 0.0, 1.0); }",
                        "width": 4, "height": 4, "uniforms": { "uGain": 0.5 },
                    })),
                )
                .await
                .unwrap(),
        );
        assert!(uniforms.contains("as GLSL ES 3.00"), "{uniforms}");
        assert!(uniforms.contains("Uniforms set: uGain."), "{uniforms}");
        assert!(
            uniforms.contains("Uniforms left at 0 (pass them in uniforms): uOther."),
            "{uniforms}"
        );
        assert!(
            uniforms.contains("center 2,2 \u{2192} 0.500, 0.000, 0.000, 1.000"),
            "{uniforms}"
        );
    };
    let outcome = tokio::time::timeout(Duration::from_secs(120), work).await;
    tools.close().await;
    outcome.expect("the shader tool took more than 120 s");
}

#[tokio::test]
async fn a_page_with_images_for_a_model_that_reads_them_comes_back_as_an_image() {
    if !has_browser() {
        return;
    }
    let tools = WebTools::new(WebToolsOptions::default());
    let work = async {
        tools
            .run(
                "open_page",
                &args(json!({ "url": "data:text/html,<title>t</title><p>hello</p>" })),
            )
            .await
            .unwrap();
        let shader = tools
            .run("render_shader", &args(json!({ "fragment": "void mainImage(out vec4 c, in vec2 p) { c = vec4(0.0, 0.0, 1.0, 1.0); }", "width": 8, "height": 8, "times": [0, 1] })))
            .await
            .unwrap();
        // The numbers, then one image per frame.
        assert_eq!(shader.len(), 3);
        assert_eq!(shader[1]["type"], "image");
        assert_eq!(shader[2]["mimeType"], "image/png");
    };
    let outcome = tokio::time::timeout(Duration::from_secs(120), work).await;
    tools.close().await;
    outcome.expect("the tools took more than 120 s");
}

#[tokio::test]
async fn a_browser_that_cannot_start_is_an_error_not_a_hang() {
    let tools = WebTools::new(WebToolsOptions {
        find_browser: std::sync::Arc::new(|| {
            Some(
                std::env::temp_dir()
                    .join("ai-bridge-no-such-browser.exe")
                    .to_string_lossy()
                    .into_owned(),
            )
        }),
        ..Default::default()
    });
    let error = tokio::time::timeout(
        Duration::from_secs(30),
        tools.run("open_page", &args(json!({ "url": "data:text/html,x" }))),
    )
    .await
    .expect("did not return")
    .unwrap_err();
    assert!(error.starts_with("could not start "), "{error}");
}

#[tokio::test]
async fn a_browser_that_exits_at_once_is_reported_with_its_exit_code() {
    // A program that is not a browser and ends at once with an error.
    let program = if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        format!(r"{root}\System32\where.exe")
    } else {
        "/bin/false".to_string()
    };
    if !std::path::Path::new(&program).exists() {
        eprintln!("skipped: {program} is not here");
        return;
    }
    let tools = WebTools::new(WebToolsOptions {
        find_browser: std::sync::Arc::new(move || Some(program.clone())),
        ..Default::default()
    });
    let error = tokio::time::timeout(
        Duration::from_secs(30),
        tools.run("open_page", &args(json!({ "url": "data:text/html,x" }))),
    )
    .await
    .expect("did not return")
    .unwrap_err();
    assert!(matches(r" exited with code \d+", &error), "{error}");
}

// --- a browser that is still starting --------------------------------------------------------------

/// A pid the fake browser wrote into a throwaway profile this process gave it, other than the
/// `known` ones. One test uses the fake at a time (the profile folders are named after this
/// process).
async fn fake_browser_pid(known: &[u32]) -> u32 {
    let prefix = format!("ai-bridge-browser-{}-", std::process::id());
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        for entry in std::fs::read_dir(std::env::temp_dir()).unwrap().flatten() {
            if !entry.file_name().to_string_lossy().starts_with(&prefix) {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(entry.path().join("fake-browser.pid")) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    if !known.contains(&pid) {
                        return pid;
                    }
                }
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the fake browser never started"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn gone(pid: u32) {
    use ai_bridge_core::cli::process_tree::{pid_state, PidState};
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while pid_state(pid) == PidState::Alive {
        assert!(
            std::time::Instant::now() < deadline,
            "process {pid} is still running"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn fake_browser_tools() -> std::sync::Arc<WebTools> {
    std::sync::Arc::new(WebTools::new(WebToolsOptions {
        find_browser: std::sync::Arc::new(|| Some(env!("CARGO_BIN_EXE_fake-browser").to_string())),
        ..Default::default()
    }))
}

// A start that is given up - the client closed its input and the call was stopped, or the app is
// going - used to leave the browser running with nobody to end it: the task that waits for the
// process outlives the call. Then the exit's last resort found nothing either, because a browser
// that was not up yet, or that a `close` in progress had taken out of the state, was not where
// `kill` looked.
#[tokio::test]
async fn a_browser_whose_start_is_given_up_is_ended_and_kill_reaches_one_that_is_starting() {
    // 1. The call is dropped while the browser starts.
    let tools = fake_browser_tools();
    let call = {
        let tools = tools.clone();
        tokio::spawn(async move {
            tools
                .run("open_page", &args(json!({ "url": "data:text/html,x" })))
                .await
        })
    };
    let pid = fake_browser_pid(&[]).await;
    call.abort();
    let _ = call.await;
    gone(pid).await;
    // The list of live browsers follows the process out. (The list is this `WebTools`' own: the
    // other tests of this binary start browsers at the same time, and a count of anything wider
    // moves with them, as would the exit's last resort below.)
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while tools.live_browsers().count() != 0 {
        assert!(
            std::time::Instant::now() < deadline,
            "a browser that exited is still listed"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 2. The exit's last resort ends a browser that is still starting.
    let tools = fake_browser_tools();
    let call = {
        let tools = tools.clone();
        tokio::spawn(async move {
            tools
                .run("open_page", &args(json!({ "url": "data:text/html,x" })))
                .await
        })
    };
    let second = fake_browser_pid(&[pid]).await;
    tools.kill();
    gone(second).await;
    let error = call.await.unwrap().unwrap_err();
    assert!(matches(r" exited with code", &error), "{error}");
}
