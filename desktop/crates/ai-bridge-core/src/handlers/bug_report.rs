//! The bug report form ([`crate::bug_report`]).
//!
//! `GET_BUG_REPORT_TARGET`: ACK `{ status: 'ok', target }`, `mail` in a build with an address for
//! reports and `issue` in one without, so the form offers only what can go there.
//!
//! `SEND_BUG_REPORT`: ACK `{ status: 'ok', target: 'mail', to, queued }` once Outlook took the mail,
//! `to` being the one recipient and `queued` whether it still waits in the Outbox of an Outlook that
//! was not running; `{ status: 'ok', target: 'issue', text }` once the browser was asked to show the
//! filled-in issue, `text` being the whole report when it was too long for that and null otherwise;
//! or `{ status: 'error', reason, detail }` with a `reason` the form has words for (`invalid`,
//! `tooLarge`, `unsupported`, `noOutlook`, `outlook`, `noBrowser`) and the detail as the check,
//! Outlook or the system said it. Nothing is read from the settings: where reports go is fixed when
//! the app is built, and the sender is the user's own Outlook or GitHub account.

use super::fields;
use crate::bug_report::{self, Environment, Failure, Reason, Report, Target};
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

pub(super) async fn get_bug_report_target(ctx: Ctx, request: Envelope) -> HandlerResult {
    ctx.ack(
        &request,
        fields([
            ("status", "ok".into()),
            (
                "target",
                Target::of(&bug_report::recipient()).as_str().into(),
            ),
        ]),
    );
    Ok(())
}

pub(super) async fn send_bug_report(ctx: Ctx, request: Envelope) -> HandlerResult {
    send_to(ctx, request, Target::of(&bug_report::recipient())).await
}

/// Show the report as a filled-in issue in the user's browser.
async fn open_issue(ctx: &Ctx, request: &Envelope, report: &Report, environment: &Environment) {
    let issue = bug_report::issue::issue(report, environment);
    if let Err(error) = ctx.services.host.open_url(&issue.url).await {
        // The address holds the report: it stays out of the window's message and the log.
        let detail = error.to_string().replace(&issue.url, "[url]");
        failure(ctx, request, &Failure::new(Reason::NoBrowser, detail));
        return;
    }
    tracing::info!(cut = issue.text.is_some(), "bug report opened as an issue");
    ctx.ack(
        request,
        fields([
            ("status", "ok".into()),
            ("target", Target::Issue.as_str().into()),
            ("text", issue.text.map_or(Value::Null, Value::String)),
        ]),
    );
}

async fn send_to(ctx: Ctx, request: Envelope, target: Target) -> HandlerResult {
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
    if target == Target::Issue {
        open_issue(&ctx, &request, &report, &environment).await;
        return Ok(());
    }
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
                    ("target", Target::Mail.as_str().into()),
                    ("to", bug_report::recipient().into()),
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
    use super::send_to;
    use crate::bug_report::{Failure, Reason, Target, RECIPIENT};
    use crate::host::HostError;
    use crate::router::Ctx;
    use crate::testing::{envelope, HostCall, TestRig};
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
        assert_eq!(ack["target"], "mail");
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

    /// The answer of a build with no address: unit tests are built with one.
    async fn answer_without_an_address(rig: &TestRig, payload: Value) -> Value {
        let (ctx, replies) = Ctx::detached(rig.services.clone(), "main");
        let request = envelope("SEND_BUG_REPORT", Some("r1"), payload);
        send_to(ctx, request, Target::Issue).await.unwrap();
        let reply = replies.lock().unwrap().remove(0);
        reply.payload.unwrap()
    }

    #[tokio::test]
    async fn the_form_can_ask_where_reports_go() {
        let rig = TestRig::new();
        rig.router()
            .handle(
                "main",
                envelope("GET_BUG_REPORT_TARGET", Some("r1"), json!({})),
            )
            .await;
        let ack = rig.sink.sent_to("main").remove(0).payload.unwrap();
        assert_eq!(ack["target"], "mail", "{ack}");
    }

    #[tokio::test]
    async fn without_an_address_the_report_opens_as_an_issue_and_no_mail_goes() {
        let rig = TestRig::new();
        let ack = answer_without_an_address(&rig, form()).await;
        assert_eq!(ack["status"], "ok", "{ack}");
        assert_eq!(ack["target"], "issue");
        assert_eq!(ack["text"], Value::Null);
        assert!(rig.mailer.mails().is_empty());
        let calls = rig.host.calls();
        let [HostCall::OpenUrl(url)] = calls.as_slice() else {
            panic!("{calls:?}");
        };
        assert!(
            url.starts_with(
                "https://github.com/Birkankader/ai-bridge-desktop/issues/new?title=The+save+button+does+nothing&body="
            ),
            "{url}"
        );
        assert!(url.contains("0.0.0-test"), "{url}");

        let mut payload = form();
        payload["description"] = json!("It stopped. ".repeat(500));
        let ack = answer_without_an_address(&rig, payload).await;
        assert!(ack["text"].as_str().unwrap().contains("It stopped. It"));
    }

    #[tokio::test]
    async fn a_browser_that_does_not_start_is_said_without_the_report() {
        let rig = TestRig::new();
        rig.host.fail_with(HostError::Failed("no browser".into()));
        let ack = answer_without_an_address(&rig, form()).await;
        assert_eq!(ack["status"], "error", "{ack}");
        assert_eq!(ack["reason"], "noBrowser");
        assert!(!ack["detail"].as_str().unwrap().contains("github.com"));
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
