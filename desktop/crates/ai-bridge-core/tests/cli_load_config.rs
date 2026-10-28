//! The CLI catalogue probe against the fake CLI: cache, sharing, expiry, the account switch, and
//! the probe's bounds. Port of `loadCliConfig.test.ts`.

mod cli_support;

use ai_bridge_core::cli::{CliConfigCache, CliContext, CliRuntime, LoadCliConfigOptions};
use ai_bridge_core::settings::AppSettings;
use ai_bridge_core::Paths;
use cli_support::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A scenario that answers the `initialize` request with one command named `name`, the way the
/// CLI does (`request_id` echoed from the request).
fn answers_with(name: &str) -> Vec<Value> {
    vec![
        json!({ "emit": { "type": "system", "subtype": "hook_started", "hook_id": "abc" } }),
        json!({ "expect": { "type": "control_request", "request": { "subtype": "initialize" } } }),
        json!({ "emit": {
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": "$stdin.request_id",
                "response": {
                    "commands": [{ "name": name, "description": "", "argumentHint": "" }],
                    "agents": [],
                    "output_style": "default",
                    "available_output_styles": [],
                    "models": [],
                    "account": { "email": "", "subscriptionType": "" },
                    "pid": 1
                }
            }
        }}),
        json!({ "sleep_ms": 600_000 }),
    ]
}

fn command_of(config: &Option<Value>) -> Option<String> {
    config.as_ref().and_then(|c| {
        c["response"]["response"]["commands"][0]["name"]
            .as_str()
            .map(str::to_owned)
    })
}

struct Rig {
    scratch: Scratch,
    /// The runtime whose spawner starts the probes, over a home of this test.
    runtime: CliRuntime,
    cache: CliConfigCache,
}

impl Drop for Rig {
    fn drop(&mut self) {
        // The probes' CLIs run in the scratch folder, which is removed after this (see `Scratch`).
        self.runtime.shutdown();
    }
}

impl Rig {
    fn new() -> Self {
        let scratch = Scratch::new();
        let home = scratch.join("home");
        std::fs::create_dir_all(&home).unwrap();
        let paths = Paths::new(&home);
        Self {
            runtime: CliRuntime::new(paths.clone(), Arc::new(AppSettings::new(paths))),
            scratch,
            cache: CliConfigCache::new(),
        }
    }

    fn context(&self, scenario: &Path) -> CliContext {
        CliContext::from_parts(FAKE_CLAUDE, self.scratch.fake_env(Some(scenario)))
    }

    fn dir(&self, name: &str) -> String {
        let dir = self.scratch.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir.to_string_lossy().into_owned()
    }

    /// How many catalogue probes have been started (the `-p` starts, not `--version`).
    fn probes(&self) -> usize {
        self.scratch
            .records()
            .iter()
            .filter(|r| r["argv"][0] == "-p")
            .count()
    }

    async fn load(
        &self,
        context: &CliContext,
        dir: &str,
        options: LoadCliConfigOptions,
    ) -> Option<Value> {
        self.cache
            .load(context, &self.runtime.spawner(), dir, options)
            .await
    }
}

fn refresh() -> LoadCliConfigOptions {
    LoadCliConfigOptions {
        refresh: true,
        ..LoadCliConfigOptions::default()
    }
}

#[tokio::test]
async fn returns_the_cli_answer_exactly_as_it_printed_it() {
    let rig = Rig::new();
    let scenario = rig
        .scratch
        .scenario("s.jsonl", &answers_with("Köprü café €"));
    let context = rig.context(&scenario);
    let config = rig
        .load(&context, &rig.dir("a"), LoadCliConfigOptions::default())
        .await
        .expect("a catalogue");
    assert_eq!(config["type"], "control_response");
    assert_eq!(config["response"]["request_id"], "config_init");
    assert_eq!(command_of(&Some(config)).as_deref(), Some("Köprü café €"));
    // The request that was sent is the documented one-liner.
    assert_eq!(
        rig.scratch.stdin_log(),
        vec![
            r#"{"type":"control_request","request_id":"config_init","request":{"subtype":"initialize"}}"#
        ]
    );
    // The probe's CLI is gone once it has answered.
    let pid = rig.scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    wait_until_gone(pid);
}

#[tokio::test]
async fn the_probe_runs_in_the_working_directory_non_persisting_and_quiet() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario("s.jsonl", &answers_with("x"));
    let mut context = rig.context(&scenario);
    context.env.set("CLAUDECODE", "1");
    let dir = rig.dir("proj");
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await
        .unwrap();
    let record = &rig.scratch.records()[0];
    assert_eq!(record["argv"][0], "-p");
    assert!(record["argv"]
        .as_array()
        .unwrap()
        .contains(&json!("--no-session-persistence")));
    assert_eq!(
        std::fs::canonicalize(record["cwd"].as_str().unwrap()).unwrap(),
        std::fs::canonicalize(&dir).unwrap()
    );
    assert_eq!(record["env"]["TERM"], "dumb");
    assert_eq!(record["env"]["CI"], "true");
    assert!(record["env"].get("CLAUDECODE").is_none());
}

#[tokio::test]
async fn caches_per_working_directory_different_projects_get_different_configs() {
    let rig = Rig::new();
    // The answer names the directory the CLI ran in.
    let scenario = rig.scratch.scenario(
        "s.jsonl",
        &[
            json!({ "expect": { "type": "control_request" } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "$stdin.request_id",
                "response": { "commands": [{ "name": "$cwd" }] } } } }),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let context = rig.context(&scenario);
    let (a, b) = (rig.dir("project-a"), rig.dir("project-b"));
    let config_a = rig
        .load(&context, &a, LoadCliConfigOptions::default())
        .await;
    let config_b = rig
        .load(&context, &b, LoadCliConfigOptions::default())
        .await;
    assert!(command_of(&config_a).unwrap().ends_with("project-a"));
    assert!(command_of(&config_b).unwrap().ends_with("project-b"));
    assert_eq!(rig.probes(), 2);
}

#[tokio::test]
async fn returns_the_cached_config_for_the_same_directory_without_respawning() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario("s.jsonl", &answers_with("skill-a"));
    let context = rig.context(&scenario);
    let dir = rig.dir("a");
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(rig.probes(), 1);
    assert_eq!(rig.cache.cached_len(), 1);
}

#[tokio::test]
async fn refresh_bypasses_the_cache_and_respawns() {
    let rig = Rig::new();
    let first = rig.scratch.scenario("first.jsonl", &answers_with("first"));
    let second = rig
        .scratch
        .scenario("second.jsonl", &answers_with("second"));
    let dir = rig.dir("a");
    let one = rig
        .load(&rig.context(&first), &dir, LoadCliConfigOptions::default())
        .await;
    // Same command, PATH and config dir: the scenario is the CLI's own business, not part of the key.
    let two = rig.load(&rig.context(&second), &dir, refresh()).await;
    assert_eq!(command_of(&one).as_deref(), Some("first"));
    assert_eq!(command_of(&two).as_deref(), Some("second"));
    assert_eq!(rig.probes(), 2);
}

#[tokio::test]
async fn joins_simultaneous_forced_refreshes_into_one_probe() {
    let rig = Rig::new();
    // The CLI waits before it answers, so all eight requests are in flight together.
    let mut steps = vec![json!({ "sleep_ms": 700 })];
    steps.extend(answers_with("shared"));
    let scenario = rig.scratch.scenario("s.jsonl", &steps);
    let context = Arc::new(rig.context(&scenario));
    let dir = rig.dir("a");
    let rig = Arc::new(rig);
    let requests: Vec<_> = (0..8)
        .map(|_| {
            let (rig, context, dir) = (rig.clone(), context.clone(), dir.clone());
            tokio::spawn(async move { rig.load(&context, &dir, refresh()).await })
        })
        .collect();
    for request in requests {
        assert_eq!(
            command_of(&request.await.unwrap()).as_deref(),
            Some("shared")
        );
    }
    assert_eq!(rig.probes(), 1);
    // The answer was cached for the next, ordinary, request.
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(rig.probes(), 1);
}

#[tokio::test]
async fn expires_completed_snapshots_so_later_openings_discover_external_changes() {
    let mut rig = Rig::new();
    rig.cache = CliConfigCache::with_lifetime(Duration::from_millis(1200));
    let scenario = rig.scratch.scenario("s.jsonl", &answers_with("skill"));
    let context = rig.context(&scenario);
    let dir = rig.dir("a");
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(rig.probes(), 1);
    tokio::time::sleep(Duration::from_millis(1300)).await;
    rig.load(&context, &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(rig.probes(), 2);
}

#[tokio::test]
async fn does_not_reuse_or_join_snapshots_from_another_cli_profile() {
    let rig = Rig::new();
    let a = rig.scratch.scenario("a.jsonl", &answers_with("account-a"));
    let b = rig.scratch.scenario("b.jsonl", &answers_with("account-b"));
    let mut context_a = rig.context(&a);
    context_a.config_dir = Some(PathBuf::from("/fixture/account-a"));
    let mut context_b = rig.context(&b);
    context_b.config_dir = Some(PathBuf::from("/fixture/account-b"));
    let dir = rig.dir("a");

    let (one, two) = tokio::join!(
        rig.load(&context_a, &dir, LoadCliConfigOptions::default()),
        rig.load(&context_b, &dir, LoadCliConfigOptions::default()),
    );
    assert_eq!(command_of(&one).as_deref(), Some("account-a"));
    assert_eq!(command_of(&two).as_deref(), Some("account-b"));
    let again = rig
        .load(&context_b, &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(command_of(&again).as_deref(), Some("account-b"));
    assert_eq!(rig.probes(), 2);
}

// After an account change: neither a snapshot nor a probe started under the old account may
// answer for the new one. (Multi-threaded: the test polls with blocking sleeps while the probe
// task runs.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn forgetting_makes_the_next_load_probe_again_rather_than_reuse_or_join_the_old_one() {
    let rig = Rig::new();
    let cached = rig
        .scratch
        .scenario("cached.jsonl", &answers_with("cached"));
    let dir = rig.dir("a");
    rig.load(&rig.context(&cached), &dir, LoadCliConfigOptions::default())
        .await;
    rig.cache.forget();
    assert_eq!(rig.cache.cached_len(), 0);

    // A slow probe under the old account...
    let mut slow_steps = vec![json!({ "sleep_ms": 1000 })];
    slow_steps.extend(answers_with("old"));
    let slow = rig.scratch.scenario("old.jsonl", &slow_steps);
    let rig = Arc::new(rig);
    let before = {
        let rig = rig.clone();
        let context = rig.context(&slow);
        let dir = dir.clone();
        tokio::spawn(async move {
            rig.load(&context, &dir, LoadCliConfigOptions::default())
                .await
        })
    };
    wait_until("the slow probe to start", Duration::from_secs(10), || {
        rig.probes() == 2
    });
    // ...then the account changes, and a fresh request must not join it.
    rig.cache.forget();
    let fresh = rig.scratch.scenario("new.jsonl", &answers_with("new"));
    let after = rig
        .load(&rig.context(&fresh), &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(command_of(&after).as_deref(), Some("new"));
    assert_eq!(rig.probes(), 3);

    // The old probe's caller still gets the old probe's answer, and it is not cached over the new.
    assert_eq!(command_of(&before.await.unwrap()).as_deref(), Some("old"));
    let latest = rig
        .load(&rig.context(&fresh), &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(command_of(&latest).as_deref(), Some("new"));
    assert_eq!(rig.probes(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn settles_after_the_deadline_when_the_cli_never_answers_and_ends_it() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario("s.jsonl", &sleeping());
    let context = rig.context(&scenario);
    let dir = rig.dir("a");
    let started = Instant::now();
    let config = rig
        .load(
            &context,
            &dir,
            LoadCliConfigOptions {
                timeout: Some(Duration::from_millis(500)),
                ..LoadCliConfigOptions::default()
            },
        )
        .await;
    assert!(config.is_none());
    assert!(started.elapsed() < Duration::from_secs(10));
    let pid = rig.scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    wait_until_gone(pid);
    wait_until("the probe to be forgotten", Duration::from_secs(10), || {
        rig.runtime.live().is_empty()
    });

    // A failed probe is not cached: the next request probes again, and can succeed.
    let good = rig.scratch.scenario("good.jsonl", &answers_with("retry"));
    let retry = rig
        .load(&rig.context(&good), &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(command_of(&retry).as_deref(), Some("retry"));
    assert_eq!(rig.probes(), 2);
}

#[tokio::test]
async fn accepts_a_final_response_without_a_newline_when_the_process_closes() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario(
        "s.jsonl",
        &[
            json!({ "expect": { "type": "control_request" } }),
            json!({ "emit": { "type": "control_response", "response": {
                "subtype": "success", "request_id": "config_init",
                "response": { "commands": [{ "name": "final" }] } } }, "newline": false }),
        ],
    );
    let config = rig
        .load(
            &rig.context(&scenario),
            &rig.dir("a"),
            LoadCliConfigOptions::default(),
        )
        .await;
    assert_eq!(command_of(&config).as_deref(), Some("final"));
}

#[tokio::test]
async fn bounds_an_unterminated_output_line_and_allows_a_fresh_attempt() {
    let rig = Rig::new();
    // Nine mebibytes without a newline: more than the 8 MiB a response line may have.
    let scenario = rig.scratch.scenario(
        "s.jsonl",
        &[
            json!({ "emit_bytes": 9 * 1024 * 1024 }),
            json!({ "sleep_ms": 600_000 }),
        ],
    );
    let dir = rig.dir("a");
    let started = Instant::now();
    let config = rig
        .load(
            &rig.context(&scenario),
            &dir,
            LoadCliConfigOptions::default(),
        )
        .await;
    assert!(config.is_none());
    assert!(
        started.elapsed() < Duration::from_secs(14),
        "must not wait for the deadline"
    );
    let pid = rig.scratch.records()[0]["pid"].as_u64().unwrap() as u32;
    wait_until_gone(pid);

    let good = rig.scratch.scenario("good.jsonl", &answers_with("after"));
    let retry = rig
        .load(&rig.context(&good), &dir, LoadCliConfigOptions::default())
        .await;
    assert_eq!(command_of(&retry).as_deref(), Some("after"));
}

#[tokio::test]
async fn settles_when_the_cli_closes_stdin_or_exits_without_answering() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario("s.jsonl", &[json!({ "exit": 0 })]);
    let started = Instant::now();
    let config = rig
        .load(
            &rig.context(&scenario),
            &rig.dir("a"),
            LoadCliConfigOptions::default(),
        )
        .await;
    assert!(config.is_none());
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn a_cli_that_cannot_be_started_is_no_catalogue_not_an_error() {
    let rig = Rig::new();
    let context = CliContext::from_parts(
        rig.scratch
            .join("no-such-claude.exe")
            .to_string_lossy()
            .into_owned(),
        process_env(),
    );
    assert!(rig
        .load(&context, &rig.dir("a"), LoadCliConfigOptions::default())
        .await
        .is_none());
    assert!(rig.runtime.live().is_empty());
}

#[tokio::test]
async fn an_acp_runtime_has_no_catalogue_until_it_is_ported() {
    let rig = Rig::new();
    let scenario = rig.scratch.scenario("s.jsonl", &answers_with("claude's"));
    let context = rig.context(&scenario);
    let dir = rig.dir("a");
    let config = rig
        .load(
            &context,
            &dir,
            LoadCliConfigOptions {
                harness: "deepseek".into(),
                ..LoadCliConfigOptions::default()
            },
        )
        .await;
    assert!(
        config.is_none(),
        "Claude's catalogue must not stand in for a harness's"
    );
    assert_eq!(rig.probes(), 0);
}
