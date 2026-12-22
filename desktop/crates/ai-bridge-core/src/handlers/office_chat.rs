//! The office's chat, from its page: `SEND_OFFICE_CHAT` says a line, `INTERACT_IN_OFFICE` sends the
//! user's figure to something in the room, `WATCH_OFFICE_CHAT` holds the lease that says the page is
//! in view (its lines are read), and `GET_OFFICE_CHAT` answers the lines heard so far. What is said
//! and done comes to every window as `OFFICE_CHAT`. None opens anything on the computer, so a paired
//! device may send them. The rules are in [`crate::office::chat`].

use crate::office::chat::{checked_interaction, checked_text};
use crate::protocol::{Envelope, MessageType};
use crate::router::{Ctx, HandlerResult};
use serde_json::{Map, Value};

pub(super) async fn send_office_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let Some(text) = request.payload_str("text") else {
        ctx.error(&request, "text must be a line of text");
        return Ok(());
    };
    let text = match checked_text(text) {
        Ok(text) => text.to_owned(),
        Err(reason) => {
            ctx.error(&request, reason);
            return Ok(());
        }
    };
    let office = &ctx.services.office;
    let said = office.say(&text).await;
    if matches!(said, Ok(Ok(_))) {
        office.answered_mentions(&ctx.services);
    }
    // What the server said about chat is part of the view (`chat`).
    office.push_if_changed(&ctx.services);
    match said {
        Ok(Ok(message)) => {
            // Every window shows it at once; the wait brings it again, and a window keeps it once.
            let mut pushed = Map::new();
            pushed.insert("messages".into(), Value::Array(vec![message.clone()]));
            ctx.services.broadcast(MessageType::OFFICE_CHAT, pushed);
            let mut answer = Map::new();
            answer.insert("message".into(), message);
            ctx.ack(&request, answer);
        }
        Ok(Err(refused)) => {
            let mut answer = Map::new();
            answer.insert("refused".into(), refused.code.into());
            answer.insert("reason".into(), refused.reason.into());
            ctx.ack(&request, answer);
        }
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `INTERACT_IN_OFFICE { kind, target }`: the user's figure walks to `target` and does `kind` there.
/// Accepted, it goes to every window at once as `OFFICE_CHAT`, as a line said does.
pub(super) async fn interact_in_office(ctx: Ctx, request: Envelope) -> HandlerResult {
    let (Some(kind), Some(target)) = (request.payload_str("kind"), request.payload_str("target"))
    else {
        ctx.error(&request, "kind and target must be text");
        return Ok(());
    };
    if let Err(reason) = checked_interaction(kind, target) {
        ctx.error(&request, reason);
        return Ok(());
    }
    let (kind, target) = (kind.to_owned(), target.to_owned());
    match ctx.services.office.interact(&kind, &target).await {
        Ok(Ok(interaction)) => {
            let mut pushed = Map::new();
            pushed.insert("messages".into(), Value::Array(vec![interaction.clone()]));
            ctx.services.broadcast(MessageType::OFFICE_CHAT, pushed);
            let mut answer = Map::new();
            answer.insert("interaction".into(), interaction);
            ctx.ack(&request, answer);
        }
        Ok(Err(refused)) => {
            let mut answer = Map::new();
            answer.insert("refused".into(), refused.code.into());
            answer.insert("reason".into(), refused.reason.into());
            ctx.ack(&request, answer);
        }
        Err(reason) => ctx.error(&request, reason),
    }
    Ok(())
}

/// `GET_OFFICE_CHAT`: the lines heard at the server the office is on now, oldest first, each as the
/// server sent it.
pub(super) async fn get_office_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let mut answer = Map::new();
    answer.insert(
        "messages".into(),
        Value::Array(ctx.services.office.chat_history()),
    );
    ctx.ack(&request, answer);
    Ok(())
}

pub(super) async fn watch_office_chat(ctx: Ctx, request: Envelope) -> HandlerResult {
    let office = &ctx.services.office;
    match request.payload_bool("watching") {
        // A page that does not say is in front of the user with its lines read.
        Some(true) => office.watch_chat(
            &ctx.services,
            &ctx.connection,
            request.payload_bool("focused").unwrap_or(true),
            request.payload_bool("historyOpen").unwrap_or(true),
        ),
        Some(false) => office.unwatch_chat(&ctx.connection),
        None => tracing::debug!("WATCH_OFFICE_CHAT without `watching`"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::office::chat::tests::{connect, FakeChat};
    use crate::testing::{envelope, TestRig};
    use serde_json::json;

    #[tokio::test]
    async fn a_line_is_checked_said_and_shown_in_every_window() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, payload) in [
            ("t1", json!({})),
            ("t2", json!({ "text": 5 })),
            ("t3", json!({ "text": "   " })),
            ("t4", json!({ "text": "two\nlines" })),
            ("t5", json!({ "text": "x".repeat(281) })),
            ("t6", json!({ "text": "hello" })),
        ] {
            router
                .handle("main", envelope("SEND_OFFICE_CHAT", Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        for id in ["t1", "t2", "t3", "t4", "t5"] {
            assert!(error(id).starts_with("text"), "{id}: {}", error(id));
        }
        assert!(error("t6").contains("not connected"));

        let server = FakeChat::start(true).await;
        connect(&rig.services.office, &server.url).await;
        router
            .handle(
                "main",
                envelope(
                    "SEND_OFFICE_CHAT",
                    Some("s1"),
                    json!({ "text": "  selam  " }),
                ),
            )
            .await;
        router
            .handle(
                "main",
                envelope("SEND_OFFICE_CHAT", Some("s2"), json!({ "text": "fast" })),
            )
            .await;
        let sent = rig.sink.sent_to("main");
        let ack = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ACK", "{id}");
            reply.payload.clone().unwrap()
        };
        let said = ack("s1");
        assert_eq!(said["message"]["text"], "selam");
        let refused = ack("s2");
        assert_eq!(refused["refused"], "tooFast");
        assert!(refused["reason"].as_str().unwrap().contains("at most"));
        // The accepted line goes to every window at once, as the server keeps it.
        let pushed: Vec<_> = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "OFFICE_CHAT")
            .collect();
        assert_eq!(pushed.len(), 1);
        assert_eq!(
            pushed[0].payload.as_ref().unwrap()["messages"],
            json!([said["message"]])
        );

        // The user's own line is in the history at once.
        router
            .handle("main", envelope("GET_OFFICE_CHAT", Some("h1"), json!({})))
            .await;
        let history = rig
            .sink
            .sent_to("main")
            .into_iter()
            .find(|e| e.request_id.as_deref() == Some("h1"))
            .unwrap();
        assert_eq!(history.kind, "ACK");
        assert_eq!(
            history.payload.unwrap()["messages"],
            json!([said["message"]])
        );
    }

    #[tokio::test]
    async fn the_history_is_empty_while_the_office_is_not_on_a_server() {
        let rig = TestRig::new();
        rig.router()
            .handle("main", envelope("GET_OFFICE_CHAT", Some("h"), json!({})))
            .await;
        let reply = rig.sink.sent_to("main").pop().unwrap();
        assert_eq!(reply.kind, "ACK");
        assert_eq!(reply.payload.unwrap()["messages"], json!([]));
    }

    #[tokio::test]
    async fn watching_has_no_answer_and_a_paired_device_may_chat() {
        let rig = TestRig::new();
        let router = rig.router();
        for watching in [
            json!({ "watching": true }),
            json!({}),
            json!({ "watching": false }),
        ] {
            router
                .handle("main", envelope("WATCH_OFFICE_CHAT", None, watching))
                .await;
        }
        assert!(rig.sink.sent_to("main").is_empty());
        // Nothing of it opens on the computer, so a paired device is not refused.
        for kind in [
            "SEND_OFFICE_CHAT",
            "WATCH_OFFICE_CHAT",
            "GET_OFFICE_CHAT",
            "OFFICE_CHAT",
            "INTERACT_IN_OFFICE",
        ] {
            assert_eq!(crate::remote::refusal(kind), None, "{kind}");
        }
    }

    #[tokio::test]
    async fn an_interaction_is_checked_sent_and_shown_in_every_window() {
        let rig = TestRig::new();
        let router = rig.router();
        for (id, payload) in [
            ("i1", json!({ "kind": "watch" })),
            ("i2", json!({ "kind": "Watch", "target": "window.1" })),
            ("i3", json!({ "kind": "watch", "target": "Window 1" })),
            ("i4", json!({ "kind": "watch", "target": "window.1" })),
        ] {
            router
                .handle("main", envelope("INTERACT_IN_OFFICE", Some(id), payload))
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let error = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ERROR", "{id}");
            reply.payload.as_ref().unwrap()["error"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(error("i1").starts_with("kind and target"));
        assert!(error("i2").starts_with("kind"));
        assert!(error("i3").starts_with("target"));
        assert!(error("i4").contains("not connected"));

        let server = FakeChat::start(true).await;
        connect(&rig.services.office, &server.url).await;
        for (id, target) in [("j1", "cooler"), ("j2", "busy")] {
            router
                .handle(
                    "main",
                    envelope(
                        "INTERACT_IN_OFFICE",
                        Some(id),
                        json!({ "kind": "drink", "target": target }),
                    ),
                )
                .await;
        }
        let sent = rig.sink.sent_to("main");
        let ack = |id: &str| {
            let reply = sent
                .iter()
                .find(|e| e.request_id.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("no answer to {id}"));
            assert_eq!(reply.kind, "ACK", "{id}");
            reply.payload.clone().unwrap()
        };
        let done = ack("j1");
        assert_eq!(done["interaction"]["target"], "cooler");
        assert_eq!(ack("j2")["refused"], "tooFast");
        let pushed: Vec<_> = rig
            .sink
            .broadcasts()
            .into_iter()
            .filter(|e| e.kind == "OFFICE_CHAT")
            .collect();
        assert_eq!(pushed.len(), 1);
        assert_eq!(
            pushed[0].payload.as_ref().unwrap()["messages"],
            json!([done["interaction"]])
        );
    }
}
