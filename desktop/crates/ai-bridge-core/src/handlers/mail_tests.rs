use super::*;
use crate::mail::{InboxReader, Listed, Mail, ReadRequest};
use crate::testing::{envelope, HostCall, TestRig};
use async_trait::async_trait;
use serde_json::json;
use std::sync::Mutex;

/// An inbox made of the mails a test puts in it.
#[derive(Default)]
struct FakeInbox {
    mails: Mutex<Vec<(Incoming, bool)>>,
    closed: Mutex<bool>,
    opened: Mutex<Vec<String>>,
}

impl FakeInbox {
    fn put(&self, mail: Incoming) {
        self.mails.lock().unwrap().insert(0, (mail, false));
    }
}

#[async_trait]
impl InboxReader for FakeInbox {
    fn supported(&self) -> bool {
        true
    }
    async fn read(&self, request: ReadRequest) -> Result<Inbox, String> {
        if *self.closed.lock().unwrap() {
            return Ok(Inbox::Closed);
        }
        let mails = self.mails.lock().unwrap().clone();
        let unknown: Vec<Incoming> = mails
            .iter()
            .filter(|(mail, _)| !request.known.contains(&mail.id))
            .map(|(mail, _)| mail.clone())
            .collect();
        Ok(Inbox::Read {
            me: "Deniz Ak".into(),
            listed: mails
                .iter()
                .map(|(mail, answered)| Listed {
                    id: mail.id.clone(),
                    answered: *answered,
                })
                .collect(),
            more: unknown.len() > request.fresh,
            fresh: unknown.into_iter().take(request.fresh).collect(),
            cut: false,
        })
    }
    async fn open(&self, id: &str) -> Result<bool, String> {
        self.opened.lock().unwrap().push(id.to_owned());
        Ok(!*self.closed.lock().unwrap())
    }
}

fn incoming(id: &str) -> Incoming {
    Incoming {
        id: id.into(),
        received: crate::time::now_millis(),
        from: format!("Ece {id}"),
        to: "Deniz Ak".into(),
        subject: format!("Subject {id}"),
        body: format!("Hello\r\n\r\n\r\n  body   of {id}"),
        ..Incoming::default()
    }
}

/// A rig whose inbox is a stand-in, with mail turned on.
fn rig() -> (TestRig, Arc<FakeInbox>) {
    let inbox = Arc::new(FakeInbox::default());
    let rig = TestRig::new_with(|services| {
        services.mail = Arc::new(Mail::new(&services.paths, inbox.clone()));
    });
    rig.services
        .mail
        .update(MailUpdate {
            enabled: Some(true),
            every_minutes: None,
        })
        .unwrap();
    (rig, inbox)
}

/// A model that says every mail it is shown waits for an answer.
async fn all_wait(text: String) -> Result<String, String> {
    let count = text.matches("=== Mail ").count();
    let mails: Vec<Value> = (1..=count)
        .map(|mail| json!({"mail": mail, "summary": format!("Summary {mail}"), "needsReply": true, "ask": "Yes or no", "due": ""}))
        .collect();
    Ok(format!("```json\n{}\n```", json!({ "mails": mails })))
}

fn notifications(rig: &TestRig) -> Vec<(String, String)> {
    rig.host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::ShowNotification(title, body, _) => Some((title, body)),
            _ => None,
        })
        .collect()
}

async fn answer(rig: &TestRig, kind: &str, payload: Value) -> Value {
    rig.router()
        .handle("main", envelope(kind, Some("r1"), payload))
        .await;
    let reply = rig.sink.sent_to("main").pop().unwrap();
    let mut payload = reply.payload.unwrap();
    payload["type"] = json!(reply.kind);
    payload
}

#[tokio::test]
async fn new_mail_is_summed_up_once_and_the_user_is_told_once() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    let asked = Mutex::new(Vec::new());
    let ask = |text: String| {
        asked.lock().unwrap().push(text.clone());
        all_wait(text)
    };
    check_with(&rig.services, ask).await;
    let view = rig.services.mail.view();
    assert_eq!(view["status"]["phase"], "ok", "{view:?}");
    assert_eq!(view["waiting"], 1);
    assert_eq!(view["mails"][0]["summary"], "Summary 1");
    let told = notifications(&rig);
    assert_eq!(
        told,
        [(
            "Ece A yan\u{131}t\u{131}n\u{131}z\u{131} bekliyor".into(),
            "Subject A\nYes or no".into()
        )]
    );
    {
        let asked = asked.lock().unwrap();
        assert!(asked[0].contains("The person's name: Deniz Ak"));
        assert!(asked[0].contains("Hello\nbody of A"), "{}", asked[0]);
        assert!(asked[0].starts_with("Write every summary, ask and due in Turkish."));
    }
    // Nothing new: the model is not asked and nobody is told again.
    check_with(&rig.services, |text| {
        asked.lock().unwrap().push(text.clone());
        all_wait(text)
    })
    .await;
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(notifications(&rig).len(), 1);
    // Answered in Outlook: it waits no longer.
    inbox.mails.lock().unwrap()[0].1 = true;
    check_with(&rig.services, all_wait).await;
    assert_eq!(rig.services.mail.view()["waiting"], 0);
}

#[tokio::test]
async fn a_full_inbox_is_read_to_the_end_in_parts_and_told_in_one_notification() {
    let (rig, inbox) = rig();
    for number in 0..FRESH + 3 {
        inbox.put(incoming(&number.to_string()));
    }
    let largest = Mutex::new(0);
    check_with(&rig.services, |text: String| {
        let count = text.matches("=== Mail ").count();
        let mut largest = largest.lock().unwrap();
        *largest = count.max(*largest);
        all_wait(text)
    })
    .await;
    assert_eq!(rig.services.mail.view()["waiting"], FRESH + 3);
    assert_eq!(*largest.lock().unwrap(), AT_ONCE);
    let told = notifications(&rig);
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0].0,
        format!(
            "{} e-posta yan\u{131}t\u{131}n\u{131}z\u{131} bekliyor",
            FRESH + 3
        )
    );
    assert!(told[0].1.ends_with(&format!("ve {FRESH} tane daha")));
}

#[tokio::test]
async fn a_model_that_fails_and_a_closed_outlook_are_said_and_lose_no_mail() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    check_with(&rig.services, |_| async {
        Err("The provider is away.".to_owned())
    })
    .await;
    let view = rig.services.mail.view();
    assert_eq!(view["status"]["phase"], "failed");
    assert_eq!(view["status"]["error"], "The provider is away.");
    assert!(notifications(&rig).is_empty());
    *inbox.closed.lock().unwrap() = true;
    check_with(&rig.services, all_wait).await;
    assert_eq!(rig.services.mail.view()["status"]["phase"], "noOutlook");
    *inbox.closed.lock().unwrap() = false;
    check_with(&rig.services, all_wait).await;
    assert_eq!(rig.services.mail.view()["waiting"], 1);
}

#[tokio::test]
async fn turning_mail_off_during_a_check_leaves_nothing_behind() {
    let (rig, inbox) = rig();
    for number in 0..AT_ONCE + 1 {
        inbox.put(incoming(&number.to_string()));
    }
    let asked = Mutex::new(0);
    check_with(&rig.services, |text| {
        *asked.lock().unwrap() += 1;
        rig.services
            .mail
            .update(MailUpdate {
                enabled: Some(false),
                every_minutes: None,
            })
            .unwrap();
        all_wait(text)
    })
    .await;
    assert_eq!(*asked.lock().unwrap(), 1, "no more mail goes to the model");
    assert!(notifications(&rig).is_empty());
    let view = rig.services.mail.view();
    assert_eq!(view["status"]["phase"], "off");
    assert_eq!(view["mails"], json!([]));
}

#[tokio::test]
async fn the_page_turns_it_on_sets_a_mail_done_and_opens_one() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    check_with(&rig.services, all_wait).await;
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    assert_eq!(
        (&view["supported"], &view["waiting"]),
        (&json!(true), &json!(1))
    );
    let view = answer(&rig, "SET_MAIL_DONE", json!({"id": "A", "done": true})).await;
    assert_eq!(view["waiting"], 0);
    assert!(rig
        .sink
        .broadcasts()
        .iter()
        .any(|sent| sent.kind == "MAIL_CHANGED"));
    let opened = answer(&rig, "OPEN_MAIL", json!({"id": "A"})).await;
    assert_eq!(opened["opened"], true);
    // Only a mail of the list is ever handed to Outlook.
    let refused = answer(&rig, "OPEN_MAIL", json!({"id": "Z"})).await;
    assert_eq!(refused["type"], "ERROR");
    assert_eq!(*inbox.opened.lock().unwrap(), ["A"]);
    let refused = answer(&rig, "UPDATE_MAIL", json!({"everyMinutes": 1})).await;
    assert_eq!(refused["type"], "ERROR");
    let view = answer(
        &rig,
        "UPDATE_MAIL",
        json!({"enabled": false, "everyMinutes": 30}),
    )
    .await;
    assert_eq!(
        (&view["enabled"], &view["everyMinutes"], &view["mails"]),
        (&json!(false), &json!(30), &json!([]))
    );
    let refused = answer(&rig, "CHECK_MAIL", json!({})).await;
    assert_eq!(refused["type"], "ERROR");
}

#[tokio::test]
async fn mail_cannot_be_turned_on_where_there_is_no_such_inbox() {
    let rig = TestRig::new();
    let refused = answer(&rig, "UPDATE_MAIL", json!({"enabled": true})).await;
    assert_eq!(refused["type"], "ERROR");
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    assert_eq!(
        (&view["supported"], &view["enabled"]),
        (&json!(false), &json!(false))
    );
}

#[test]
fn only_what_the_answer_says_of_a_mail_that_was_asked_about_counts() {
    let judged = read_judged(
        r#"Here: {"mails":[{"mail":"2","summary":" Two\n lines ","needsReply":false,"ask":"left out","due":"x"},
            {"mail":0,"summary":"none"},{"mail":9,"summary":"none"},{"mail":1,"summary":""},
            {"mail":2,"summary":"again","needsReply":true}]}"#,
        2,
    );
    assert_eq!(judged[0], None);
    let second = judged[1].as_ref().unwrap();
    assert_eq!(second.summary, "Two lines");
    assert!(!second.needs_reply && second.ask.is_empty() && second.due.is_empty());
    assert_eq!(read_judged("I cannot do that.", 2), [None, None]);
    // Not `true`, not a wait.
    let judged = read_judged(
        r#"{"mails":[{"mail":1,"summary":"s","needsReply":"yes"}]}"#,
        1,
    );
    assert!(!judged[0].as_ref().unwrap().needs_reply);
}
