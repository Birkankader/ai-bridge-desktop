//! `SEND_BUG_REPORT`: the bug report form's send ([`crate::bug_report`]).
//!
//! ACK `{ status: 'ok', to, queued }` once Outlook took the mail, `to` being the one recipient and
//! `queued` whether it still waits in the Outbox of an Outlook that was not running, or
//! `{ status: 'error', reason, detail }` with a `reason` the form has words for (`invalid`,
//! `tooLarge`, `unsupported`, `noOutlook`, `outlook`, `noRecipient`) and the detail as the check or
//! Outlook said it. Nothing is read from the settings: the recipient is fixed when the app is built
//! (`noRecipient` in a build without one) and the sender is the user's own Outlook account.

use super::fields;
use crate::bug_report::{self, Environment, Failure};
use crate::protocol::Envelope;
use crate::router::{Ctx, HandlerResult};
use crate::sysinfo;
use serde_json::Map;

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
    if let Err(error) = bug_report::recipient(bug_report::RECIPIENT) {
        failure(&ctx, &request, &error);
        return Ok(());
    }
    let payload = request.payload_object().cloned().unwrap_or_else(Map::new);
    let report = match bug_report::parse_report(&payload) {
        Ok(report) => report,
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
    let mail = bug_report::mail(&report, &environment, &ctx.services.paths.logs_dir()).await;
    let attachments = mail.attachments.len();
    match ctx.services.bug_report_mailer.send(mail).await {
        Ok(sent) => {
            tracing::info!(
                attachments,
                logs = report.include_logs,
                queued = sent.queued,
                "bug report sent"
            );
            ctx.ack(
                &request,
                fields([
                    ("status", "ok".into()),
                    ("to", bug_report::RECIPIENT.into()),
                    ("queued", sent.queued.into()),
                ]),
            );
        }
        Err(error) => failure(&ctx, &request, &error),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::bug_report::{Failure, Reason, RECIPIENT};
    use crate::testing::{envelope, TestRig};
    use serde_json::{json, Value};

    fn form() -> Value {
        json!({
            "title": "The save button does nothing",
            "description": "Pressing Save in Settings does nothing.",
            "severity": "medium",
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
    async fn a_report_goes_to_the_one_recipient_with_the_end_of_the_log() {
        let rig = TestRig::new();
        std::fs::create_dir_all(rig.paths.logs_dir()).unwrap();
        std::fs::write(
            rig.paths.logs_dir().join("desktop.log"),
            "a line of the log\n",
        )
        .unwrap();

        let ack = answer(&rig, form()).await;
        assert_eq!(ack["status"], "ok", "{ack}");
        assert_eq!(ack["to"], RECIPIENT);
        assert_eq!(ack["queued"], false);
        assert_eq!(ack["requestId"], "r1");

        let mails = rig.mailer.mails();
        assert_eq!(mails.len(), 1);
        let mail = &mails[0];
        assert_eq!(mail.to, RECIPIENT);
        assert_eq!(
            mail.subject,
            "[AI Bridge] Bug report (Medium): The save button does nothing"
        );
        assert!(mail.body.contains("Version: 0.0.0-test\n"));
        assert!(mail.body.contains("Page: /settings/about\n"));
        let names: Vec<_> = mail.attachments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["desktop.log"]);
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
        assert_eq!(ack["status"], "ok", "{ack}");
        assert_eq!(rig.mailer.mails()[0].to, RECIPIENT);
    }

    #[tokio::test]
    async fn what_outlook_said_comes_back_with_its_reason() {
        let rig = TestRig::new();
        rig.mailer.fail_with(Failure::new(
            Reason::NoOutlook,
            "80040154 Class not registered",
        ));
        let ack = answer(&rig, form()).await;
        assert_eq!(ack["status"], "error");
        assert_eq!(ack["reason"], "noOutlook");
        assert_eq!(ack["detail"], "80040154 Class not registered");
    }

    #[tokio::test]
    async fn a_form_without_a_title_is_refused_before_anything_is_sent() {
        let rig = TestRig::new();
        let mut payload = form();
        payload["title"] = json!(" ");
        let ack = answer(&rig, payload).await;
        assert_eq!(ack["reason"], "invalid");
        assert!(rig.mailer.mails().is_empty());
    }
}
