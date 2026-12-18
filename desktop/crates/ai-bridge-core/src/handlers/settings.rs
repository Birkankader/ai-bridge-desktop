//! Settings handlers: `getSettings.ts`, `saveSettings.ts`, `getClaudeSettings.ts`,
//! `saveClaudeSettings.ts`, `getClaudeConfigDir.ts`, `saveClaudeConfigDir.ts`.
//!
//! Response shapes are the Node ones, field for field. Two things differ on purpose:
//!
//! * `ideAttached` is always `false` and `ideProduct` empty: there is no IDE. The keys stay so the
//!   response is the one the UI was written against.
//! * Claude's data directory is resolved per request ([`crate::settings::AppSettings::claude_config_dir`])
//!   instead of being projected onto a process-wide variable at the start of every message.

use super::{fields, is_project_scope, watch_project};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use crate::settings::claude::{
    read_claude_settings, read_merged_claude_settings, read_project_claude_settings,
    save_claude_setting_to_scope,
};
use serde_json::{Map, Value};

fn scope_of(request: &Envelope) -> Option<&str> {
    request.payload_str("scope")
}

fn overrides_value(overrides: Vec<String>) -> Value {
    Value::Array(overrides.into_iter().map(Value::String).collect())
}

fn missing_value_error(key: &str) -> crate::settings::SaveResult {
    crate::settings::SaveResult::Error(format!("{key} requires a value"))
}

/// `GET_SETTINGS`: the app settings for a scope, then the state of the settings file.
pub(super) async fn get_settings(ctx: Ctx, request: Envelope) -> HandlerResult {
    let settings = &ctx.services.settings;
    let working_dir = request.payload_non_empty_str("workingDir");
    if let Some(dir) = working_dir {
        watch_project(&ctx, dir);
    }

    let (values, overrides) = match (scope_of(&request), working_dir) {
        (Some("global"), _) => (settings.read_file().await, Vec::new()),
        (Some("project"), Some(dir)) => {
            let values = settings.read_project(dir).await;
            // Project scope does not touch the global file, so learn its state here rather than
            // reporting a stale one.
            settings.refresh_problem().await;
            (values, Vec::new())
        }
        // Default: merged (for runtime use)
        _ => {
            let merged = settings.read_merged(working_dir).await;
            (merged.settings, merged.overrides)
        }
    };

    let chat_dir = ctx.services.paths.chat_dir().to_string_lossy().into_owned();
    let mut answer = fields([
        ("status", "ok".into()),
        ("settings", Value::Object(values)),
        ("overrides", overrides_value(overrides)),
        ("ideAttached", false.into()),
        ("ideProduct", "".into()),
        // The folder of the chats without a project, so a window in a project can tell its chats
        // and pins apart from the Chat side's.
        ("chatDir", chat_dir.clone().into()),
    ]);
    if working_dir
        .is_some_and(|dir| crate::projects::working_dir::is_same_working_dir(dir, &chat_dir))
    {
        answer.insert("chatWithoutFolder".into(), true.into());
    } else if let Some(dir) = working_dir {
        // A restored window can still name a project that moved while the app was closed.
        // Keep the diagnostic separate from settings so it can never be saved as a preference.
        let error = match tokio::fs::metadata(dir).await {
            Ok(meta) if meta.is_dir() => None,
            Ok(_) => Some(std::io::ErrorKind::NotADirectory.to_string()),
            Err(err) => Some(err.to_string()),
        };
        if let Some(error) = error {
            answer.insert("projectError".into(), error.into());
        }
    }
    ctx.ack(&request, answer);

    // After the ACK, so a client that just mounted has its subscription in place. Every settings
    // read refreshes the problem first, so this both raises the warning on load and clears it once
    // the file is readable again.
    let status = match settings.problem() {
        Some(problem) => fields([
            ("unreadable", true.into()),
            ("filePath", problem.file_path.into()),
            ("reason", problem.reason.into()),
        ]),
        None => fields([("unreadable", false.into())]),
    };
    ctx.send(MessageType::SETTINGS_FILE_STATUS, status);
    Ok(())
}

/// `SAVE_SETTINGS`: save one key, broadcast the merged result, then ACK `{ requestId, ...result }`.
pub(super) async fn save_settings(ctx: Ctx, request: Envelope) -> HandlerResult {
    let key = request.payload_str("key").unwrap_or("undefined");
    let project_scope = is_project_scope(&request);
    let working_dir = request.payload_non_empty_str("workingDir");

    let result = match request.payload_value("value") {
        Some(value) => {
            ctx.services
                .settings
                .save_setting_to_scope(key, value, project_scope, working_dir)
                .await
        }
        None => missing_value_error(key),
    };

    // A project-scoped CLI path takes effect for that project once the CLI driver reads it (R1).
    // `Claude.refresh` of `saveSettings.ts` read the Windows user environment again first: the CLI
    // the user just pointed at is started with the connection values as they are now. (A no-op
    // wherever there is no Windows user environment.)
    if result.is_ok() && key == "cliPath" {
        ctx.services.user_env.refresh().await;
    }
    if result.is_ok() && key == crate::app_update::UPDATE_CHANNEL_KEY {
        ctx.services.app_updates.channel_changed();
    }
    // Whether the computer may sleep, and the screen turn off and lock, takes effect at once, and
    // only from the global file.
    if result.is_ok()
        && [
            crate::tasks::keep_awake::KEY,
            crate::tasks::keep_awake::SCREEN_KEY,
        ]
        .contains(&key)
        && !project_scope
    {
        let saved = Value::Object(ctx.services.settings.read_file().await);
        ctx.services
            .tasks
            .keep_awake()
            .set_from_settings(Some(&saved));
    }
    if result.is_ok() {
        let merged = ctx.services.settings.read_merged(working_dir).await;
        let mut payload = fields([
            ("settings", Value::Object(merged.settings)),
            ("overrides", overrides_value(merged.overrides)),
        ]);
        // `{ settings, overrides, workingDir }` in `saveSettings.ts`: `workingDir` goes out exactly as it
        // came in (`JSON.stringify` drops only `undefined`), so an explicit `null` is echoed as `null`
        // and the webview's `hasOwnProperty('workingDir')` check (`SettingsContext.tsx`) sees it.
        if let Some(dir) = request.payload_value("workingDir") {
            payload.insert("workingDir".into(), dir.clone());
        }
        ctx.broadcast(MessageType::SETTINGS_CHANGED, payload);
    }
    ctx.ack(&request, result.to_fields());
    Ok(())
}

/// `GET_CLAUDE_SETTINGS`: Claude Code's own settings (`~/.claude/settings.json` and project `.claude/`).
pub(super) async fn get_claude_settings(ctx: Ctx, request: Envelope) -> HandlerResult {
    let working_dir = request.payload_non_empty_str("workingDir");
    if let Some(dir) = working_dir {
        watch_project(&ctx, dir);
    }
    let config_dir = ctx.services.settings.claude_config_dir(working_dir).await;

    let (values, overrides) = match (scope_of(&request), working_dir) {
        (Some("global"), _) => (read_claude_settings(&config_dir).await, Vec::new()),
        (Some("project"), Some(dir)) => (read_project_claude_settings(dir).await, Vec::new()),
        _ => read_merged_claude_settings(&config_dir, working_dir).await,
    };

    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("settings", Value::Object(values)),
            ("overrides", overrides_value(overrides)),
        ]),
    );
    Ok(())
}

/// `SAVE_CLAUDE_SETTINGS`: a null (or missing) value deletes the key.
pub(super) async fn save_claude_settings(ctx: Ctx, request: Envelope) -> HandlerResult {
    let key = request.payload_str("key").unwrap_or("undefined");
    let value = request
        .payload_value("value")
        .cloned()
        .unwrap_or(Value::Null);
    let working_dir = request.payload_non_empty_str("workingDir");
    let config_dir = ctx.services.settings.claude_config_dir(working_dir).await;

    let result = save_claude_setting_to_scope(
        &config_dir,
        key,
        &value,
        is_project_scope(&request),
        working_dir,
    )
    .await;

    if result.is_ok() {
        let (settings, overrides) = read_merged_claude_settings(&config_dir, working_dir).await;
        ctx.broadcast(
            MessageType::CLAUDE_SETTINGS_CHANGED,
            fields([
                ("settings", Value::Object(settings)),
                ("overrides", overrides_value(overrides)),
            ]),
        );
    }
    ctx.ack(&request, result.to_fields());
    Ok(())
}

/// `env.CLAUDE_CONFIG_DIR` out of a settings object, when it is a non-blank string.
fn env_config_dir(settings: &Map<String, Value>) -> Option<String> {
    settings
        .get("env")
        .and_then(Value::as_object)
        .and_then(|env| env.get("CLAUDE_CONFIG_DIR"))
        .and_then(Value::as_str)
        .filter(|dir| !dir.trim().is_empty())
        .map(str::to_owned)
}

/// `GET_CLAUDE_CONFIG_DIR`: the Claude config directory state for the settings UI.
///
/// * `effective`: the directory in use for the selected scope, computed from the files (global tab:
///   the global setting; project tab: project over global), then the inherited startup value, then
///   `~/.claude`;
/// * `globalSetting` / `projectSetting`: what the app settings `env` declare;
/// * `inherited`: the value the app inherited from the environment at startup (lets the UI offer to
///   persist a transiently-set value). (#123)
pub(super) async fn get_claude_config_dir(ctx: Ctx, request: Envelope) -> HandlerResult {
    let settings = &ctx.services.settings;
    let working_dir = request.payload_non_empty_str("workingDir");
    let project_scope = is_project_scope(&request);

    let global = settings.read_file().await;
    let project = match working_dir {
        Some(dir) => settings.read_project(dir).await,
        None => Map::new(),
    };
    let global_setting = env_config_dir(&global);
    let project_setting = env_config_dir(&project);
    let inherited = ctx
        .services
        .paths
        .inherited_claude_config_dir()
        .map(|dir| dir.display().to_string());
    let fallback = inherited.clone().unwrap_or_else(|| {
        ctx.services
            .paths
            .home()
            .join(".claude")
            .display()
            .to_string()
    });

    let effective = if project_scope {
        project_setting
            .clone()
            .or_else(|| global_setting.clone())
            .unwrap_or(fallback)
    } else {
        global_setting.clone().unwrap_or(fallback)
    };

    let opt = |value: Option<String>| value.map_or(Value::Null, Value::String);
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            ("effective", effective.into()),
            ("globalSetting", opt(global_setting)),
            ("projectSetting", opt(project_setting)),
            ("inherited", opt(inherited)),
        ]),
    );
    Ok(())
}

/// `SAVE_CLAUDE_CONFIG_DIR`: persist `CLAUDE_CONFIG_DIR` into the app settings `env` map at the
/// requested scope. A blank value removes the override.
pub(super) async fn save_claude_config_dir(ctx: Ctx, request: Envelope) -> HandlerResult {
    let value = request
        .payload_str("value")
        .filter(|v| !v.trim().is_empty());
    let working_dir = request.payload_non_empty_str("workingDir");

    let result = ctx
        .services
        .settings
        .save_env_var_to_scope(
            "CLAUDE_CONFIG_DIR",
            value,
            is_project_scope(&request),
            working_dir,
        )
        .await;

    if result.is_ok() {
        let merged = ctx.services.settings.read_merged(working_dir).await;
        ctx.broadcast(
            MessageType::SETTINGS_CHANGED,
            fields([
                ("settings", Value::Object(merged.settings)),
                ("overrides", overrides_value(merged.overrides)),
            ]),
        );
    }
    ctx.ack(&request, result.to_fields());
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use crate::user_env::{
        EnvApplier, LaunchGate, Snapshot, UserEnv, UserEnvError, UserEnvStore, Values,
    };
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    /// A registry in memory that counts its reads.
    #[derive(Default)]
    struct CountingStore {
        reads: Mutex<usize>,
    }

    impl UserEnvStore for CountingStore {
        fn read(&self) -> Result<Snapshot, UserEnvError> {
            *self.reads.lock().unwrap() += 1;
            Ok(Snapshot {
                values: Values::default(),
                machine: Values::default(),
            })
        }

        fn write(&self, _: &str, _: &str) -> Result<(), UserEnvError> {
            Err(UserEnvError)
        }

        fn broadcast_change(&self) {}
    }

    struct NoEnv;
    impl EnvApplier for NoEnv {
        fn set(&self, _: &str, _: Option<&str>) {}
    }

    fn rig_reading(store: Arc<CountingStore>) -> TestRig {
        TestRig::new_with(|services| {
            services.user_env =
                Arc::new(UserEnv::new(store, Arc::new(NoEnv), true).with_gate(LaunchGate::new()));
        })
    }

    // `Claude.refresh` of `saveSettings.ts`: a saved CLI path reads the Windows user environment
    // again, so the CLI it names starts with the connection values the user has now.
    #[tokio::test]
    async fn saving_the_cli_path_reads_the_windows_user_environment_again() {
        let store = Arc::new(CountingStore::default());
        let rig = rig_reading(store.clone());
        let router = rig.router();

        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s1"),
                    json!({ "key": "cliPath", "value": "claude-next", "scope": "global" }),
                ),
            )
            .await;

        assert_eq!(*store.reads.lock().unwrap(), 1);
        assert_eq!(ack_payload(&rig, "s1")["status"], "ok");
    }

    #[tokio::test]
    async fn saving_another_setting_does_not_touch_the_windows_user_environment() {
        let store = Arc::new(CountingStore::default());
        let rig = rig_reading(store.clone());
        let router = rig.router();

        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s2"),
                    json!({ "key": "theme", "value": "dark", "scope": "global" }),
                ),
            )
            .await;

        assert_eq!(*store.reads.lock().unwrap(), 0);
    }

    fn ack_payload(rig: &TestRig, request_id: &str) -> Value {
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK" && e.request_id.as_deref() == Some(request_id))
            .unwrap_or_else(|| panic!("no ACK for {request_id}"))
            .payload
            .unwrap()
    }

    #[tokio::test]
    async fn get_settings_answers_with_the_node_shape_then_the_file_status() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle("main", envelope("GET_SETTINGS", Some("r1"), json!({})))
            .await;

        let sent = rig.sink.sent_to("main");
        let kinds: Vec<_> = sent.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, vec!["ACK", "SETTINGS_FILE_STATUS"]);

        let ack = ack_payload(&rig, "r1");
        assert_eq!(ack["requestId"], "r1");
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["overrides"], json!([]));
        assert_eq!(ack["ideAttached"], false);
        assert_eq!(ack["ideProduct"], "");
        assert_eq!(
            ack["chatDir"],
            rig.paths.chat_dir().to_string_lossy().as_ref()
        );
        assert_eq!(ack["settings"]["theme"], "system");
        assert_eq!(ack["settings"]["fontSize"], 12);
        let keys: Vec<_> = ack.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            vec![
                "requestId",
                "status",
                "settings",
                "overrides",
                "ideAttached",
                "ideProduct",
                "chatDir"
            ]
        );

        assert_eq!(sent[1].payload, Some(json!({ "unreadable": false })));
        assert_eq!(sent[1].request_id, None);
        // The defaults were written to ~/.ai-bridge/settings.js on first read.
        assert!(rig.paths.settings_file().exists());
    }

    #[tokio::test]
    async fn a_saved_font_size_of_13_still_reads_back_as_13() {
        // The clean-install default is 12 now; an explicitly saved value is the
        // user's choice and is never rewritten by a default change.
        let rig = TestRig::new();
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            rig.paths.settings_file(),
            "export default { fontSize: 13 };\n",
        )
        .unwrap();
        rig.router()
            .handle("main", envelope("GET_SETTINGS", Some("r1"), json!({})))
            .await;
        let ack = ack_payload(&rig, "r1");
        assert_eq!(ack["settings"]["fontSize"], 13);
    }

    #[tokio::test]
    async fn get_settings_reports_a_corrupt_file_without_touching_it() {
        let rig = TestRig::new();
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(rig.paths.settings_file(), "export default { theme: ").unwrap();
        let router = rig.router();
        router
            .handle("main", envelope("GET_SETTINGS", Some("r1"), json!({})))
            .await;

        let status = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "SETTINGS_FILE_STATUS")
            .unwrap()
            .payload
            .unwrap();
        assert_eq!(status["unreadable"], true);
        assert!(status["filePath"]
            .as_str()
            .unwrap()
            .ends_with("settings.js"));
        assert!(!status["reason"].as_str().unwrap().is_empty());
        assert_eq!(
            std::fs::read_to_string(rig.paths.settings_file()).unwrap(),
            "export default { theme: "
        );
    }

    #[tokio::test]
    async fn get_settings_reads_the_global_the_project_and_the_merge() {
        let rig = TestRig::new();
        let project = rig.project_dir("p1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("SAVE_SETTINGS", Some("s1"), json!({ "key": "fontSize", "value": 20, "scope": "project", "workingDir": project })),
            )
            .await;
        assert_eq!(ack_payload(&rig, "s1")["status"], "ok");

        router
            .handle(
                "main",
                envelope(
                    "GET_SETTINGS",
                    Some("g"),
                    json!({ "scope": "global", "workingDir": project }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope(
                    "GET_SETTINGS",
                    Some("p"),
                    json!({ "scope": "project", "workingDir": project }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("GET_SETTINGS", Some("m"), json!({ "workingDir": project })),
            )
            .await;

        assert_eq!(ack_payload(&rig, "g")["settings"]["fontSize"], 12);
        assert_eq!(ack_payload(&rig, "g")["overrides"], json!([]));
        assert_eq!(
            ack_payload(&rig, "p")["settings"],
            json!({ "fontSize": 20 })
        );
        let merged = ack_payload(&rig, "m");
        assert_eq!(merged["settings"]["fontSize"], 20);
        assert_eq!(merged["overrides"], json!(["fontSize"]));
    }

    #[tokio::test]
    async fn save_settings_acks_the_result_and_broadcasts_the_merged_settings() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s1"),
                    json!({ "key": "theme", "value": "dark" }),
                ),
            )
            .await;

        let ack = ack_payload(&rig, "s1");
        assert_eq!(ack, json!({ "requestId": "s1", "status": "ok" }));
        let broadcast = rig.sink.broadcasts();
        assert_eq!(broadcast.len(), 1);
        assert_eq!(broadcast[0].kind, "SETTINGS_CHANGED");
        assert_eq!(broadcast[0].request_id, None);
        let payload = broadcast[0].payload.as_ref().unwrap();
        assert_eq!(payload["settings"]["theme"], "dark");
        assert_eq!(payload["overrides"], json!([]));
        assert!(payload.get("workingDir").is_none());
        // and it is on disk in the documented format
        assert!(std::fs::read_to_string(rig.paths.settings_file())
            .unwrap()
            .contains("theme: \"dark\","));
    }

    #[tokio::test]
    async fn keeping_the_computer_awake_while_the_app_is_open_takes_effect_when_saved() {
        use crate::host::Awake;
        use crate::testing::HostCall;
        let rig = TestRig::new();
        let router = rig.router();
        let awake = |rig: &TestRig| {
            rig.host
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    HostCall::SetKeepAwake(awake) => Some(awake),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let save = |id: &'static str, key: &'static str, value: Value| {
            envelope(
                "SAVE_SETTINGS",
                Some(id),
                json!({ "key": key, "value": value }),
            )
        };
        router
            .handle("main", save("a", "keepAwake", json!("whileOpen")))
            .await;
        assert_eq!(ack_payload(&rig, "a")["status"], "ok");
        assert_eq!(
            awake(&rig),
            vec![Awake::Computer],
            "held with nothing running"
        );
        router
            .handle("main", save("s", "keepScreenAwake", json!(true)))
            .await;
        assert_eq!(ack_payload(&rig, "s")["status"], "ok");
        assert_eq!(awake(&rig), vec![Awake::Computer, Awake::Screen]);
        router
            .handle("main", save("b", "keepAwake", json!("off")))
            .await;
        assert_eq!(
            awake(&rig),
            vec![Awake::Computer, Awake::Screen, Awake::Off]
        );
        router
            .handle("main", save("c", "keepAwake", json!("always")))
            .await;
        assert_ne!(ack_payload(&rig, "c")["status"], "ok", "not a choice");
        router
            .handle("main", save("d", "keepScreenAwake", json!("yes")))
            .await;
        assert_ne!(ack_payload(&rig, "d")["status"], "ok", "not a boolean");
        assert_eq!(
            awake(&rig),
            vec![Awake::Computer, Awake::Screen, Awake::Off]
        );
    }

    #[tokio::test]
    async fn save_settings_names_the_project_in_the_broadcast() {
        let rig = TestRig::new();
        let project = rig.project_dir("p1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("SAVE_SETTINGS", Some("s1"), json!({ "key": "theme", "value": "light", "scope": "project", "workingDir": project })),
            )
            .await;
        let broadcast = rig.sink.broadcasts();
        let payload = broadcast[0].payload.as_ref().unwrap();
        assert_eq!(payload["workingDir"], json!(project));
        assert_eq!(payload["settings"]["theme"], "light");
        assert_eq!(payload["overrides"], json!(["theme"]));
    }

    // `saveSettings.ts` sends `workingDir` as it received it; the webview tells "this save was for no
    // project" (null) from "no workingDir key" with `hasOwnProperty`.
    #[tokio::test]
    async fn save_settings_echoes_a_null_working_dir_as_null() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s1"),
                    json!({ "key": "theme", "value": "dark", "workingDir": null }),
                ),
            )
            .await;
        assert_eq!(ack_payload(&rig, "s1")["status"], "ok");
        let broadcast = rig.sink.broadcasts();
        assert_eq!(broadcast.len(), 1);
        let payload = broadcast[0].payload.as_ref().unwrap();
        assert!(payload.as_object().unwrap().contains_key("workingDir"));
        assert_eq!(payload["workingDir"], Value::Null);
        // Same key order as `{ settings, overrides, workingDir }`.
        let keys: Vec<_> = payload.as_object().unwrap().keys().cloned().collect();
        assert_eq!(keys, vec!["settings", "overrides", "workingDir"]);
        assert!(serde_json::to_string(payload)
            .unwrap()
            .ends_with(r#","workingDir":null}"#));
    }

    #[tokio::test]
    async fn save_settings_echoes_an_empty_working_dir_too() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s1"),
                    json!({ "key": "theme", "value": "dark", "workingDir": "" }),
                ),
            )
            .await;
        let broadcast = rig.sink.broadcasts();
        assert_eq!(broadcast[0].payload.as_ref().unwrap()["workingDir"], "");
    }

    #[tokio::test]
    async fn a_rejected_save_acks_the_error_and_broadcasts_nothing() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_SETTINGS",
                    Some("s1"),
                    json!({ "key": "fontSize", "value": 99 }),
                ),
            )
            .await;
        assert_eq!(
            ack_payload(&rig, "s1"),
            json!({ "requestId": "s1", "status": "error", "error": "fontSize must be an integer between 8 and 32" })
        );
        assert!(rig.sink.broadcasts().is_empty());

        router
            .handle(
                "main",
                envelope("SAVE_SETTINGS", Some("s2"), json!({ "key": "theme" })),
            )
            .await;
        assert_eq!(ack_payload(&rig, "s2")["status"], "error");
    }

    #[tokio::test]
    async fn claude_settings_round_trip_through_the_claude_config_dir() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope(
                    "SAVE_CLAUDE_SETTINGS",
                    Some("c1"),
                    json!({ "key": "model", "value": "opus" }),
                ),
            )
            .await;
        assert_eq!(
            ack_payload(&rig, "c1"),
            json!({ "requestId": "c1", "status": "ok" })
        );
        let broadcast = rig.sink.broadcasts();
        assert_eq!(broadcast[0].kind, "CLAUDE_SETTINGS_CHANGED");
        assert_eq!(
            broadcast[0].payload.as_ref().unwrap()["settings"]["model"],
            "opus"
        );

        router
            .handle(
                "main",
                envelope("GET_CLAUDE_SETTINGS", Some("c2"), json!({})),
            )
            .await;
        let ack = ack_payload(&rig, "c2");
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["settings"], json!({ "model": "opus" }));
        assert_eq!(ack["overrides"], json!([]));
        assert!(rig.paths.home().join(".claude/settings.json").exists());

        router
            .handle(
                "main",
                envelope(
                    "SAVE_CLAUDE_SETTINGS",
                    Some("c3"),
                    json!({ "key": "model", "value": null }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("GET_CLAUDE_SETTINGS", Some("c4"), json!({})),
            )
            .await;
        assert_eq!(ack_payload(&rig, "c4")["settings"], json!({}));
    }

    #[tokio::test]
    async fn claude_config_dir_reports_the_state_the_settings_ui_needs() {
        let rig = TestRig::new();
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("GET_CLAUDE_CONFIG_DIR", Some("d1"), json!({})),
            )
            .await;
        let ack = ack_payload(&rig, "d1");
        let default_dir = rig.paths.home().join(".claude").display().to_string();
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["effective"], json!(default_dir));
        assert_eq!(ack["globalSetting"], Value::Null);
        assert_eq!(ack["projectSetting"], Value::Null);
        assert_eq!(ack["inherited"], Value::Null);

        router
            .handle(
                "main",
                envelope(
                    "SAVE_CLAUDE_CONFIG_DIR",
                    Some("d2"),
                    json!({ "value": "D:/claude-global" }),
                ),
            )
            .await;
        assert_eq!(
            ack_payload(&rig, "d2"),
            json!({ "requestId": "d2", "status": "ok" })
        );
        let project = rig.project_dir("p1");
        router
            .handle(
                "main",
                envelope("SAVE_CLAUDE_CONFIG_DIR", Some("d3"), json!({ "value": "D:/claude-project", "scope": "project", "workingDir": project })),
            )
            .await;

        router
            .handle(
                "main",
                envelope(
                    "GET_CLAUDE_CONFIG_DIR",
                    Some("d4"),
                    json!({ "workingDir": project }),
                ),
            )
            .await;
        let global_tab = ack_payload(&rig, "d4");
        assert_eq!(global_tab["effective"], "D:/claude-global");
        assert_eq!(global_tab["globalSetting"], "D:/claude-global");
        assert_eq!(global_tab["projectSetting"], "D:/claude-project");

        router
            .handle(
                "main",
                envelope(
                    "GET_CLAUDE_CONFIG_DIR",
                    Some("d5"),
                    json!({ "workingDir": project, "scope": "project" }),
                ),
            )
            .await;
        assert_eq!(ack_payload(&rig, "d5")["effective"], "D:/claude-project");

        // A blank value removes the override.
        router
            .handle(
                "main",
                envelope(
                    "SAVE_CLAUDE_CONFIG_DIR",
                    Some("d6"),
                    json!({ "value": "   " }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("GET_CLAUDE_CONFIG_DIR", Some("d7"), json!({})),
            )
            .await;
        assert_eq!(ack_payload(&rig, "d7")["globalSetting"], Value::Null);
        assert_eq!(ack_payload(&rig, "d7")["effective"], json!(default_dir));
    }

    #[tokio::test]
    async fn a_window_that_names_a_project_keeps_its_settings_watched_until_it_goes_away() {
        let rig = TestRig::new();
        let project = rig.project_dir("p1");
        let router = rig.router();
        router
            .handle(
                "main",
                envelope("GET_SETTINGS", Some("a"), json!({ "workingDir": project })),
            )
            .await;
        router
            .handle(
                "main",
                envelope("GET_SETTINGS", Some("b"), json!({ "workingDir": project })),
            )
            .await;
        let watched = rig.services.watcher.watch_count();
        assert!(watched > 0);
        router.disconnect("main");
        assert_eq!(rig.services.watcher.watch_count(), 0);
    }
}
