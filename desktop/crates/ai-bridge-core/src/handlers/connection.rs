//! `GET_WINDOWS_USER_ENV`, `SAVE_WINDOWS_USER_ENV` and `TEST_CONNECTION` (`connectionSettings.ts`,
//! one handler for the three in Node, routed by `handlers/index.ts`).
//!
//! * `GET_WINDOWS_USER_ENV` answers `ACK { requestId, status: 'ok', supported: false }` off Windows
//!   and `ACK { status: 'ok', supported: true, values: { ANTHROPIC_AUTH_TOKEN, ANTHROPIC_BASE_URL,
//!   ANTHROPIC_MODEL } }` on it (empty strings for what is not set);
//! * `SAVE_WINDOWS_USER_ENV { key, value }` answers `ACK { status: 'ok' }`;
//! * `TEST_CONNECTION { values }` answers `ACK { status: 'ok', code, httpStatus? }`, or
//!   `ACK { status: 'error' }` when `values` is not the three strings.
//!
//! `TEST_CONNECTION` trusts the certificates of the PEM file `NODE_EXTRA_CA_CERTS` names, as the CLI
//! does, and takes the name from where the CLI would: Claude's `settings.json` `env`, then the app
//! settings' `env`, then the environment the CLI is started with (the app's own, which also holds
//! what the Windows user environment gave it). Reading only the app's own environment reported a
//! certificate failure for a gateway the CLI reaches fine.
//!
//! Every failure is `ACK { status: 'error' }` and nothing else: neither native error messages nor
//! request values belong in logs or ACKs (they may hold a token), and the error never becomes an
//! `ERROR`. The values of a request are only ever handed to the store and the transport.

use super::fields;
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::services::Services;
use crate::settings::claude::read_merged_claude_settings;
use crate::user_env::ConnectionEnv;
use serde_json::{Map, Value};
use std::ffi::OsString;

/// The variable the CLI (a Node program) reads for extra trusted certificates.
const EXTRA_CA_CERTS: &str = "NODE_EXTRA_CA_CERTS";

/// The `NODE_EXTRA_CA_CERTS` the CLI would get, or `None`. A value the user set in Claude's own
/// `settings.json` `env` wins, then the app settings' `env`, then the environment the CLI inherits;
/// a blank value counts as unset at each step.
async fn extra_ca_certs_of_the_cli(services: &Services) -> Option<OsString> {
    fn from_env_block(settings: &Map<String, Value>) -> Option<OsString> {
        settings
            .get("env")
            .and_then(Value::as_object)
            .and_then(|env| env.get(EXTRA_CA_CERTS))
            .and_then(Value::as_str)
            .filter(|path| !path.trim().is_empty())
            .map(OsString::from)
    }
    let claude_dir = services.settings.claude_config_dir(None).await;
    let (claude_settings, _) = read_merged_claude_settings(&claude_dir, None).await;
    if let Some(path) = from_env_block(&claude_settings) {
        return Some(path);
    }
    let context = services.cli.context(None).await;
    from_env_block(&context.settings).or_else(|| {
        context
            .env
            .get_non_empty(EXTRA_CA_CERTS)
            .map(OsString::from)
    })
}

fn error_ack(ctx: &Ctx, request: &Envelope) {
    ctx.ack(request, fields([("status", "error".into())]));
}

pub(super) async fn get_windows_user_env(ctx: Ctx, request: Envelope) -> HandlerResult {
    match ctx.services.user_env.get().await {
        Ok(None) => ctx.ack(
            &request,
            fields([("status", "ok".into()), ("supported", false.into())]),
        ),
        Ok(Some(values)) => ctx.ack(
            &request,
            fields([
                ("status", "ok".into()),
                ("supported", true.into()),
                ("values", Value::Object(values.to_json())),
            ]),
        ),
        Err(_) => error_ack(&ctx, &request),
    }
    Ok(())
}

pub(super) async fn save_windows_user_env(ctx: Ctx, request: Envelope) -> HandlerResult {
    let key = request.payload_value("key").unwrap_or(&Value::Null);
    let value = request.payload_value("value").unwrap_or(&Value::Null);
    match ctx.services.user_env.save(key, value).await {
        Ok(()) => ctx.ack(&request, fields([("status", "ok".into())])),
        Err(_) => error_ack(&ctx, &request),
    }
    Ok(())
}

pub(super) async fn test_connection(ctx: Ctx, request: Envelope) -> HandlerResult {
    let values = request
        .payload_value("values")
        .and_then(ConnectionEnv::from_request);
    let Some(values) = values else {
        error_ack(&ctx, &request);
        return Ok(());
    };

    let extra_ca_certs = extra_ca_certs_of_the_cli(&ctx.services).await;
    let result = ctx
        .services
        .user_env
        .test_connection(&values, extra_ca_certs)
        .await;
    let mut ack: Map<String, Value> =
        fields([("status", "ok".into()), ("code", result.code.into())]);
    if let Some(status) = result.http_status {
        ack.insert("httpStatus".into(), status.into());
    }
    ctx.ack(&request, ack);
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use crate::user_env::{
        ConnectionTransport, EnvApplier, Snapshot, TransportError, TransportRequest,
        TransportResponse, UserEnv, UserEnvError, UserEnvStore, Values,
    };
    use async_trait::async_trait;
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct MemoryStore {
        user: Mutex<[Option<String>; 3]>,
        fail: Mutex<bool>,
    }

    impl UserEnvStore for MemoryStore {
        fn read(&self) -> Result<Snapshot, UserEnvError> {
            if *self.fail.lock().unwrap() {
                return Err(UserEnvError);
            }
            Ok(Snapshot {
                values: self.user.lock().unwrap().clone(),
                machine: Values::default(),
            })
        }

        fn write(&self, key: &str, value: &str) -> Result<(), UserEnvError> {
            if *self.fail.lock().unwrap() {
                return Err(UserEnvError);
            }
            let index = crate::user_env::CONNECTION_ENV_KEYS
                .iter()
                .position(|k| *k == key)
                .ok_or(UserEnvError)?;
            self.user.lock().unwrap()[index] = (!value.is_empty()).then(|| value.to_owned());
            Ok(())
        }

        fn broadcast_change(&self) {}
    }

    struct NoEnv;
    impl EnvApplier for NoEnv {
        fn set(&self, _key: &str, _value: Option<&str>) {}
    }

    struct Gateway {
        answer: Result<TransportResponse, TransportError>,
        asked: Mutex<Vec<TransportRequest>>,
    }

    #[async_trait]
    impl ConnectionTransport for Gateway {
        async fn post(
            &self,
            request: &TransportRequest,
        ) -> Result<TransportResponse, TransportError> {
            self.asked.lock().unwrap().push(request.clone());
            self.answer.clone()
        }
    }

    fn rig(supported: bool, store: Arc<MemoryStore>, gateway: Arc<Gateway>) -> TestRig {
        let mut rig = TestRig::new();
        Arc::get_mut(&mut rig.services)
            .expect("services are not shared yet")
            .user_env = Arc::new(
            UserEnv::new(store, Arc::new(NoEnv), supported)
                .with_transport(gateway)
                .with_gate(crate::user_env::LaunchGate::new()),
        );
        rig
    }

    fn silent_gateway() -> Arc<Gateway> {
        Arc::new(Gateway {
            answer: Err(TransportError::Unreachable),
            asked: Mutex::default(),
        })
    }

    async fn answer(rig: &TestRig, kind: &str, payload: Value) -> Value {
        let router = rig.router();
        router
            .handle("main", envelope(kind, Some("r1"), payload))
            .await;
        let sent = rig.sink.sent_to("main");
        assert_eq!(sent.len(), 1, "exactly one answer: {sent:?}");
        assert_eq!(sent[0].kind, "ACK", "never an ERROR");
        sent[0].payload.clone().unwrap()
    }

    fn keys(ack: &Value) -> Vec<&str> {
        ack.as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[tokio::test]
    async fn reads_the_user_environment_with_empty_strings_for_what_is_not_set() {
        let store = Arc::new(MemoryStore::default());
        store.user.lock().unwrap()[0] = Some("existing-secret".into());
        let rig = rig(true, store, silent_gateway());
        let ack = answer(&rig, "GET_WINDOWS_USER_ENV", json!({})).await;
        assert_eq!(keys(&ack), ["requestId", "status", "supported", "values"]);
        assert_eq!(ack["requestId"], "r1");
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["supported"], true);
        assert_eq!(
            ack["values"],
            json!({
                "ANTHROPIC_AUTH_TOKEN": "existing-secret",
                "ANTHROPIC_BASE_URL": "",
                "ANTHROPIC_MODEL": ""
            })
        );
    }

    #[tokio::test]
    async fn off_windows_the_page_is_told_it_is_unsupported() {
        let rig = rig(false, Arc::new(MemoryStore::default()), silent_gateway());
        let ack = answer(&rig, "GET_WINDOWS_USER_ENV", json!({})).await;
        assert_eq!(keys(&ack), ["requestId", "status", "supported"]);
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["supported"], false);
    }

    #[tokio::test]
    async fn a_failed_read_is_an_error_ack_without_text() {
        let store = Arc::new(MemoryStore::default());
        *store.fail.lock().unwrap() = true;
        let rig = rig(true, store, silent_gateway());
        let ack = answer(&rig, "GET_WINDOWS_USER_ENV", json!({})).await;
        assert_eq!(ack, json!({ "requestId": "r1", "status": "error" }));
    }

    #[tokio::test]
    async fn saves_one_key_and_answers_ok() {
        let store = Arc::new(MemoryStore::default());
        let rig = rig(true, store.clone(), silent_gateway());
        let ack = answer(
            &rig,
            "SAVE_WINDOWS_USER_ENV",
            json!({ "key": "ANTHROPIC_MODEL", "value": "m" }),
        )
        .await;
        assert_eq!(ack, json!({ "requestId": "r1", "status": "ok" }));
        assert_eq!(store.user.lock().unwrap()[2].as_deref(), Some("m"));
    }

    #[tokio::test]
    async fn every_refused_or_failed_save_is_the_same_bare_error_ack() {
        let store = Arc::new(MemoryStore::default());
        let rig_ok = rig(true, store.clone(), silent_gateway());
        for payload in [
            json!({ "key": "PATH", "value": "bad" }),
            json!({ "key": "ANTHROPIC_MODEL", "value": "a\nb" }),
            json!({ "key": "ANTHROPIC_MODEL" }),
            json!({}),
        ] {
            let router = rig_ok.router();
            router
                .handle(
                    "main",
                    envelope("SAVE_WINDOWS_USER_ENV", Some("r1"), payload),
                )
                .await;
        }
        let acks = rig_ok.sink.sent_to("main");
        assert_eq!(acks.len(), 4);
        for ack in acks {
            assert_eq!(ack.kind, "ACK");
            assert_eq!(
                ack.payload.unwrap(),
                json!({ "requestId": "r1", "status": "error" })
            );
        }
        assert_eq!(*store.user.lock().unwrap(), [None, None, None]);

        // Not Windows, and a failing store.
        let rig_other = rig(false, Arc::new(MemoryStore::default()), silent_gateway());
        let ack = answer(
            &rig_other,
            "SAVE_WINDOWS_USER_ENV",
            json!({ "key": "ANTHROPIC_MODEL", "value": "m" }),
        )
        .await;
        assert_eq!(ack, json!({ "requestId": "r1", "status": "error" }));

        let failing = Arc::new(MemoryStore::default());
        *failing.fail.lock().unwrap() = true;
        let rig_failing = rig(true, failing, silent_gateway());
        let ack = answer(
            &rig_failing,
            "SAVE_WINDOWS_USER_ENV",
            json!({ "key": "ANTHROPIC_MODEL", "value": "m" }),
        )
        .await;
        assert_eq!(ack, json!({ "requestId": "r1", "status": "error" }));
    }

    fn values(token: &str, base_url: &str, model: &str) -> Value {
        json!({ "values": {
            "ANTHROPIC_AUTH_TOKEN": token, "ANTHROPIC_BASE_URL": base_url, "ANTHROPIC_MODEL": model
        } })
    }

    #[tokio::test]
    async fn a_connection_test_answers_ok_with_the_code_and_the_http_status() {
        let gateway = Arc::new(Gateway {
            answer: Ok(TransportResponse {
                status: 200,
                body: br#"{"type":"message","role":"assistant","content":[]}"#.to_vec(),
            }),
            asked: Mutex::default(),
        });
        let rig = rig(true, Arc::new(MemoryStore::default()), gateway.clone());
        let ack = answer(
            &rig,
            "TEST_CONNECTION",
            values(
                "fixture-only-token",
                "https://gw.example/gateway",
                "office-model",
            ),
        )
        .await;
        assert_eq!(keys(&ack), ["requestId", "status", "code", "httpStatus"]);
        assert_eq!(ack["status"], "ok");
        assert_eq!(ack["code"], "connected");
        assert_eq!(ack["httpStatus"], 200);
        let asked = gateway.asked.lock().unwrap();
        assert_eq!(
            asked[0].url.as_str(),
            "https://gw.example/gateway/v1/messages"
        );
    }

    // The CLI trusts the certificates of NODE_EXTRA_CA_CERTS wherever it gets the variable from; the
    // test of the connection used to look at the app's own environment alone, so a gateway behind
    // the company's CA that the CLI reaches was reported here as a certificate failure (N6 of the
    // R3 re-validation).
    #[tokio::test]
    async fn a_connection_test_trusts_the_extra_certificates_the_cli_would_get() {
        let ok = || {
            Ok(TransportResponse {
                status: 200,
                body: br#"{"type":"message","role":"assistant","content":[]}"#.to_vec(),
            })
        };
        // One more test on the same rig: the gateway is asked once more.
        async fn test_with(rig: &TestRig, gateway: &Gateway) {
            let asked = gateway.asked.lock().unwrap().len();
            let router = rig.router();
            router
                .handle(
                    "main",
                    envelope(
                        "TEST_CONNECTION",
                        Some("r1"),
                        values("t", "https://gw.example", "m"),
                    ),
                )
                .await;
            assert_eq!(gateway.asked.lock().unwrap().len(), asked + 1);
        }
        let seen = |gateway: &Gateway| gateway.asked.lock().unwrap().last().unwrap().clone();

        // Nothing set anywhere: the system's roots alone.
        let gateway = Arc::new(Gateway {
            answer: ok(),
            asked: Mutex::default(),
        });
        let rig = rig(true, Arc::new(MemoryStore::default()), gateway.clone());
        test_with(&rig, &gateway).await;
        // (The test process may itself carry the variable; what is checked below is where it comes
        // from when it is set in the settings.)
        let inherited = seen(&gateway).extra_ca_certs;

        // Claude's own settings.json `env`.
        let claude_dir = rig.paths.default_claude_config_dir();
        std::fs::create_dir_all(&claude_dir).unwrap();
        std::fs::write(
            claude_dir.join("settings.json"),
            r#"{ "env": { "NODE_EXTRA_CA_CERTS": "C:/corp/claude-roots.pem" } }"#,
        )
        .unwrap();
        test_with(&rig, &gateway).await;
        assert_eq!(
            seen(&gateway).extra_ca_certs,
            Some("C:/corp/claude-roots.pem".into())
        );

        // The app settings' `env`, when Claude's has none.
        std::fs::remove_file(claude_dir.join("settings.json")).unwrap();
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            rig.paths.settings_file(),
            "export default { env: { NODE_EXTRA_CA_CERTS: \"C:/corp/app-roots.pem\" } };
",
        )
        .unwrap();
        test_with(&rig, &gateway).await;
        assert_eq!(
            seen(&gateway).extra_ca_certs,
            Some("C:/corp/app-roots.pem".into())
        );

        // Claude's wins over the app's; a blank value is no value.
        std::fs::write(
            claude_dir.join("settings.json"),
            r#"{ "env": { "NODE_EXTRA_CA_CERTS": "C:/corp/claude-roots.pem" } }"#,
        )
        .unwrap();
        test_with(&rig, &gateway).await;
        assert_eq!(
            seen(&gateway).extra_ca_certs,
            Some("C:/corp/claude-roots.pem".into())
        );
        std::fs::write(
            claude_dir.join("settings.json"),
            r#"{ "env": { "NODE_EXTRA_CA_CERTS": "  " } }"#,
        )
        .unwrap();
        test_with(&rig, &gateway).await;
        assert_eq!(
            seen(&gateway).extra_ca_certs,
            Some("C:/corp/app-roots.pem".into())
        );

        // Neither in settings: whatever the CLI inherits (which is the app's own environment).
        std::fs::remove_file(claude_dir.join("settings.json")).unwrap();
        std::fs::write(
            rig.paths.settings_file(),
            "export default {};
",
        )
        .unwrap();
        test_with(&rig, &gateway).await;
        assert_eq!(seen(&gateway).extra_ca_certs, inherited);
    }

    #[tokio::test]
    async fn a_connection_test_without_a_status_leaves_the_field_out() {
        let rig = rig(true, Arc::new(MemoryStore::default()), silent_gateway());
        let ack = answer(
            &rig,
            "TEST_CONNECTION",
            values("t", "https://gw.example", "m"),
        )
        .await;
        assert_eq!(keys(&ack), ["requestId", "status", "code"]);
        assert_eq!(ack["code"], "unreachable");

        // Validation answers come the same way.
        let rig = rig_for_validation();
        let ack = answer(&rig, "TEST_CONNECTION", values("t", "not a url", "m")).await;
        assert_eq!(ack["code"], "invalidUrl");
        assert!(ack.get("httpStatus").is_none());
    }

    fn rig_for_validation() -> TestRig {
        rig(true, Arc::new(MemoryStore::default()), silent_gateway())
    }

    #[tokio::test]
    async fn malformed_values_are_an_error_ack_and_never_reach_the_network() {
        let gateway = silent_gateway();
        let rig = rig(true, Arc::new(MemoryStore::default()), gateway.clone());
        let long = "x".repeat(32761);
        let router = rig.router();
        for payload in [
            json!({}),
            json!({ "values": null }),
            json!({ "values": "text" }),
            json!({ "values": { "ANTHROPIC_AUTH_TOKEN": "t" } }),
            json!({ "values": { "ANTHROPIC_AUTH_TOKEN": 1, "ANTHROPIC_BASE_URL": "u", "ANTHROPIC_MODEL": "m" } }),
            values(&long, "https://gw.example", "m"),
        ] {
            router
                .handle("main", envelope("TEST_CONNECTION", Some("r1"), payload))
                .await;
        }
        let acks = rig.sink.sent_to("main");
        assert_eq!(acks.len(), 6);
        for ack in acks {
            assert_eq!(
                ack.payload.unwrap(),
                json!({ "requestId": "r1", "status": "error" })
            );
        }
        assert!(gateway.asked.lock().unwrap().is_empty());
    }
}
