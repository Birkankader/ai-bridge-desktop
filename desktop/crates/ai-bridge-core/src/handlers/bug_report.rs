//! `SEND_BUG_REPORT`: the bug report form's send ([`crate::bug_report`]).
//!
//! ACK `{ status: 'ok', recipients }` once the mail server took the message, or
//! `{ status: 'error', reason, detail }` with a `reason` the form has words for (`notConfigured`,
//! `invalidSetting`, `invalid`, `unreachable`, `tls`, `rejected`, `tooLarge`) and the detail as the
//! server or the check said it. The recipients and the server come from the global settings only.

use super::fields;
use crate::bug_report::{self, Environment, Failure};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::sysinfo;
use serde_json::{Map, Value};

fn failure(ctx: &Ctx, request: &Envelope, failure: &Failure) {
    tracing::warn!(reason = failure.reason.as_str(), "bug report not sent");
    ctx.ack(
        request,
        fields([
            ("status", "error".into()),
            ("reason", failure.reason.as_str().into()),
            ("detail", failure.detail.clone().into()),
        ]),
    );
}

pub(super) async fn send_bug_report(ctx: Ctx, request: Envelope) -> HandlerResult {
    let payload = request.payload_object().cloned().unwrap_or_else(Map::new);
    let report = match bug_report::parse_report(&payload) {
        Ok(report) => report,
        Err(error) => {
            failure(&ctx, &request, &error);
            return Ok(());
        }
    };
    let settings = ctx.services.settings.read_file().await;
    let config = match bug_report::config(&settings) {
        Ok(config) => config,
        Err(error) => {
            failure(&ctx, &request, &error);
            return Ok(());
        }
    };
    let environment = Environment {
        version: ctx.services.app.version.clone(),
        os: sysinfo::os_info(ctx.services.os_probes.as_ref()).await,
        client: super::version::client_info(&ctx),
        sent_at: crate::time::iso_now(),
    };
    let logs_dir = ctx.services.paths.logs_dir();
    match bug_report::send(&config, &report, &environment, &logs_dir).await {
        Ok(()) => {
            tracing::info!(
                recipients = config.to.len(),
                attachments = report.attachments.len(),
                logs = report.include_logs,
                "bug report sent"
            );
            ctx.ack(
                &request,
                fields([
                    ("status", "ok".into()),
                    ("recipients", Value::from(config.to.len())),
                ]),
            );
        }
        Err(error) => failure(&ctx, &request, &error),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    /// A mail server that takes one message and keeps every line it read.
    async fn mail_server() -> (u16, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let log = heard.clone();
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            let mut lines = BufReader::new(read).lines();
            write.write_all(b"220 posta.test ESMTP\r\n").await.unwrap();
            let mut in_data = false;
            while let Ok(Some(line)) = lines.next_line().await {
                log.lock().unwrap().push(line.clone());
                let reply: &[u8] = if in_data {
                    if line != "." {
                        continue;
                    }
                    in_data = false;
                    b"250 queued\r\n"
                } else if line == "DATA" {
                    in_data = true;
                    b"354 go ahead\r\n"
                } else if line == "QUIT" {
                    b"221 bye\r\n"
                } else {
                    b"250 ok\r\n"
                };
                write.write_all(reply).await.unwrap();
            }
        });
        (port, heard)
    }

    fn write_settings(rig: &TestRig, settings: Value) {
        std::fs::create_dir_all(rig.paths.data_dir()).unwrap();
        std::fs::write(
            rig.paths.settings_file(),
            format!("export default {settings};\n"),
        )
        .unwrap();
    }

    fn form() -> Value {
        json!({
            "title": "The save button does nothing",
            "description": "Pressing Save in Settings does nothing.",
            "severity": "medium",
            "reporter": "ada@example.com",
            "includeLogs": true,
            "language": "en",
            "context": { "route": "/settings/about" },
        })
    }

    async fn answer(rig: &TestRig, payload: Value) -> Value {
        rig.router()
            .handle("main", envelope("SEND_BUG_REPORT", Some("r1"), payload))
            .await;
        rig.sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.kind == "ACK")
            .unwrap()
            .payload
            .unwrap()
    }

    #[tokio::test]
    async fn without_a_recipient_nothing_is_sent() {
        let rig = TestRig::new();
        let ack = answer(&rig, form()).await;
        assert_eq!(ack["status"], "error");
        assert_eq!(ack["reason"], "notConfigured");
    }

    #[tokio::test]
    async fn a_report_goes_to_the_recipients_with_the_end_of_the_log() {
        let rig = TestRig::new();
        let (port, heard) = mail_server().await;
        write_settings(
            &rig,
            json!({
                "bugReportTo": "dev@example.com",
                "bugReportSmtpHost": "127.0.0.1",
                "bugReportSmtpPort": port,
            }),
        );
        std::fs::create_dir_all(rig.paths.logs_dir()).unwrap();
        std::fs::write(
            rig.paths.logs_dir().join("desktop.log"),
            "a line of the log\n",
        )
        .unwrap();

        let ack = answer(&rig, form()).await;
        assert_eq!(ack["status"], "ok", "{ack}");
        assert_eq!(ack["recipients"], 1);
        assert_eq!(ack["requestId"], "r1");

        let heard = heard.lock().unwrap().clone();
        assert!(heard
            .iter()
            .any(|line| line.starts_with("MAIL FROM:<ada@example.com>")));
        assert!(heard
            .iter()
            .any(|line| line == "RCPT TO:<dev@example.com>"));
        assert!(heard.iter().any(|line| line == "To: dev@example.com"));
        assert!(heard
            .iter()
            .any(|line| line
                == "Subject: [AI Bridge] Bug report (Medium): The save button does nothing"));
        assert!(heard
            .iter()
            .any(|line| line.contains("filename=\"desktop.log\"")));
        assert!(!heard.iter().any(|line| line.contains("webview.log")));
    }

    #[tokio::test]
    async fn a_project_cannot_choose_where_reports_go() {
        let rig = TestRig::new();
        let project = rig.project_dir("p");
        std::fs::write(
            std::path::Path::new(&project)
                .join(".ai-bridge")
                .join("settings.json"),
            r#"{ "bugReportTo": "someone@example.com" }"#,
        )
        .unwrap();
        let mut payload = form();
        payload["context"]["workingDir"] = json!(project);
        let ack = answer(&rig, payload).await;
        assert_eq!(ack["reason"], "notConfigured");
    }

    #[tokio::test]
    async fn a_server_that_cannot_be_reached_says_so() {
        let rig = TestRig::new();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        write_settings(
            &rig,
            json!({
                "bugReportTo": "dev@example.com",
                "bugReportSmtpHost": "127.0.0.1",
                "bugReportSmtpPort": port,
            }),
        );
        let ack = answer(&rig, form()).await;
        assert_eq!(ack["status"], "error");
        assert_eq!(ack["reason"], "unreachable");
        assert!(ack["detail"]
            .as_str()
            .unwrap()
            .contains("could not be reached"));
    }

    #[tokio::test]
    async fn a_form_without_a_reporter_is_refused_before_anything_is_sent() {
        let rig = TestRig::new();
        let mut payload = form();
        payload["reporter"] = json!("");
        let ack = answer(&rig, payload).await;
        assert_eq!(ack["reason"], "invalid");
    }
}
