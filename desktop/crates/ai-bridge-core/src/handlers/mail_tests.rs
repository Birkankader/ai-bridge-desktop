use super::*;
use crate::mail::{InboxReader, Listed, Mail, ReadRequest, Reread};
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
    replies: Mutex<Vec<(String, String)>>,
    refuses: Mutex<bool>,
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
    async fn reread(&self, ids: Vec<String>) -> Result<Option<Reread>, String> {
        let mails = self.mails.lock().unwrap();
        Ok(Some(Reread {
            me: "Deniz Ak".into(),
            mails: mails
                .iter()
                .map(|(mail, _)| mail.clone())
                .filter(|mail| ids.contains(&mail.id))
                .collect(),
        }))
    }
    async fn reply(&self, id: &str, text: &str) -> Result<bool, String> {
        if *self.refuses.lock().unwrap() {
            return Err("Outlook refused".into());
        }
        if *self.closed.lock().unwrap() {
            return Ok(false);
        }
        self.replies
            .lock()
            .unwrap()
            .push((id.to_owned(), text.to_owned()));
        Ok(true)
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
            ..MailUpdate::default()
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
        assert!(asked[0].starts_with("Write every summary, ask and due in Turkish,"));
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

/// The summaries have a language of their own: an English interface changes only the words of the
/// notification.
#[tokio::test]
async fn summaries_are_turkish_until_the_setting_says_english_whatever_the_interface_is() {
    let (rig, inbox) = rig();
    let asked = Mutex::new(Vec::new());
    let ask = |text: String| {
        asked.lock().unwrap().push(text.clone());
        all_wait(text)
    };
    let set = |key: &'static str, value: &'static str| {
        let settings = &rig.services.settings;
        async move {
            assert!(settings
                .save_setting_to_scope(key, &json!(value), false, None)
                .await
                .is_ok());
        }
    };
    set("uiLanguage", "english").await;
    inbox.put(incoming("A"));
    check_with(&rig.services, ask).await;
    set("uiLanguage", "turkish").await;
    set("autoTextLanguage", "english").await;
    inbox.put(incoming("B"));
    check_with(&rig.services, ask).await;

    let asked = asked.lock().unwrap();
    assert!(asked[0].starts_with("Write every summary, ask and due in Turkish,"));
    assert!(asked[1].starts_with("Write every summary, ask and due in English,"));
    let told: Vec<String> = notifications(&rig).into_iter().map(|told| told.0).collect();
    assert_eq!(
        told,
        [
            "Ece A waits for your answer",
            "Ece B yan\u{131}t\u{131}n\u{131}z\u{131} bekliyor"
        ]
    );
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
                ..MailUpdate::default()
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
async fn a_mail_that_waits_gets_one_draft_and_nothing_is_sent_by_itself() {
    let (rig, inbox) = rig();
    inbox.put(Incoming {
        reply_to: "Destek".into(),
        ..incoming("A")
    });
    let asked = Mutex::new(Vec::new());
    let write = |text: String| {
        asked.lock().unwrap().push(text);
        async { Ok("```\nMerhaba,\n[hangi g\u{fc}n] uygun.\n```".to_owned()) }
    };
    // Before a check that ended well there is nothing to write.
    write_replies_with(&rig.services, write).await;
    check_with(&rig.services, all_wait).await;
    write_replies_with(&rig.services, write).await;
    write_replies_with(&rig.services, write).await;
    let asked = asked.into_inner().unwrap();
    assert_eq!(asked.len(), 1, "one request, once");
    assert!(asked[0].contains("The person's name: Deniz Ak") && asked[0].contains("body of A"));
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    let mail = &view["mails"][0];
    assert_eq!(mail["draft"], "Merhaba,\n[hangi g\u{fc}n] uygun.");
    assert_eq!(mail["replyTo"], "Destek");
    assert_eq!(
        (&view["drafting"], &view["waiting"]),
        (&json!(null), &json!(1))
    );
    assert!(inbox.replies.lock().unwrap().is_empty());
}

#[tokio::test]
async fn no_reply_is_written_to_a_mail_that_does_not_wait() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    inbox.put(incoming("B"));
    inbox.put(Incoming {
        private: true,
        ..incoming("P")
    });
    check_with(&rig.services, all_wait).await;
    answer(&rig, "SET_MAIL_DONE", json!({"id": "A", "done": true})).await;
    answer(&rig, "SET_MAIL_DRAFT", json!({"id": "B", "draft": ""})).await;
    write_replies_with(&rig.services, |_| async { panic!("a reply was asked for") }).await;
}

#[tokio::test]
async fn a_model_that_writes_nothing_is_asked_three_times_and_again_when_the_user_asks() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    check_with(&rig.services, all_wait).await;
    let asked = Mutex::new(0);
    let fail = |_: String| {
        *asked.lock().unwrap() += 1;
        async { Err("no answer".to_owned()) }
    };
    for _ in 0..5 {
        write_replies_with(&rig.services, fail).await;
    }
    assert_eq!(*asked.lock().unwrap(), 3);
    answer(&rig, "CHECK_MAIL", json!({})).await;
    write_replies_with(&rig.services, |_| async { Ok("Olur.".to_owned()) }).await;
    let view = rig.services.mail.view();
    assert_eq!(view["mails"][0]["draft"], "Olur.");
}

#[tokio::test]
async fn the_reply_leaves_once_with_the_users_words_when_they_press_send() {
    let (rig, inbox) = rig();
    inbox.put(incoming("A"));
    check_with(&rig.services, all_wait).await;
    let send = |text: &str| json!({"id": "A", "text": text});
    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", send("  ")).await["type"],
        "ERROR"
    );
    let unknown = json!({"id": "Z", "text": "Olur."});
    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", unknown).await["type"],
        "ERROR"
    );

    // Outlook closed, or refusing: nothing is lost and the mail still waits.
    *inbox.closed.lock().unwrap() = true;
    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", send("Olur.")).await["sent"],
        false
    );
    *inbox.closed.lock().unwrap() = false;
    *inbox.refuses.lock().unwrap() = true;
    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", send("Olur.")).await["type"],
        "ERROR"
    );
    *inbox.refuses.lock().unwrap() = false;
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    assert_eq!(
        (&view["waiting"], &view["mails"][0]["draft"]),
        (&json!(1), &json!("Olur."))
    );

    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", send("Olur, cuma.\n")).await["sent"],
        true
    );
    assert_eq!(
        answer(&rig, "SEND_MAIL_REPLY", send("Olur, cuma.")).await["type"],
        "ERROR"
    );
    assert_eq!(
        *inbox.replies.lock().unwrap(),
        [("A".to_owned(), "Olur, cuma.".to_owned())]
    );
    // Outlook does not say yet that the mail was answered: it stays answered here.
    check_with(&rig.services, all_wait).await;
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    let mail = &view["mails"][0];
    assert_eq!(
        (&view["waiting"], &mail["answered"]),
        (&json!(0), &json!(true))
    );
    assert_eq!(mail.get("draft"), None, "a reply that left is not kept");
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

/// The reply follows the setting too, not the language of the mail or of the interface.
#[tokio::test]
async fn a_draft_is_turkish_until_the_setting_says_english() {
    let (rig, inbox) = rig();
    let asked = Mutex::new(Vec::new());
    let write = |text: String| {
        asked.lock().unwrap().push(text);
        async { Ok("Olur.".to_owned()) }
    };
    inbox.put(incoming("A"));
    check_with(&rig.services, all_wait).await;
    write_replies_with(&rig.services, write).await;
    assert!(rig
        .services
        .settings
        .save_setting_to_scope("autoTextLanguage", &json!("english"), false, None)
        .await
        .is_ok());
    inbox.put(incoming("B"));
    check_with(&rig.services, all_wait).await;
    write_replies_with(&rig.services, write).await;
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert!(asked[0].starts_with("Write the reply in Turkish, whatever language the mail is in."));
    assert!(asked[1].starts_with("Write the reply in English, whatever language the mail is in."));
    assert!(!REPLY_SYSTEM.contains("the language of the mail"));
}

#[tokio::test]
async fn a_sender_on_the_users_list_is_summed_up_and_waits_and_gets_no_draft() {
    let (rig, inbox) = rig();
    inbox.put(Incoming {
        address: "ece@example.com".into(),
        ..incoming("A")
    });
    inbox.put(incoming("B"));
    let view = answer(
        &rig,
        "UPDATE_MAIL",
        json!({"noDraftAdd": " ECE@example.com "}),
    )
    .await;
    assert_eq!(view["noDraftFor"], json!(["ECE@example.com"]));
    check_with(&rig.services, all_wait).await;
    let asked = Mutex::new(Vec::new());
    let write = |text: String| {
        asked.lock().unwrap().push(text);
        async { Ok("Olur.".to_owned()) }
    };
    write_replies_with(&rig.services, write).await;
    let view = answer(&rig, "GET_MAIL", json!({})).await;
    assert_eq!(view["waiting"], 2);
    let mails = view["mails"].as_array().unwrap();
    let of = |id: &str| mails.iter().find(|mail| mail["id"] == id).unwrap();
    assert_eq!(of("A")["noDraftRule"], "ECE@example.com");
    assert!(of("A")["summary"].is_string() && of("A").get("draft").is_none());
    assert_eq!(of("B")["draft"], "Olur.");
    assert_eq!(
        asked.lock().unwrap().len(),
        1,
        "nothing of A went to the model for a draft"
    );

    // Off the list again, the draft follows at the next check.
    let view = answer(
        &rig,
        "UPDATE_MAIL",
        json!({"noDraftRemove": "ece@example.com"}),
    )
    .await;
    assert_eq!(view["noDraftFor"], json!([]));
    write_replies_with(&rig.services, write).await;
    assert_eq!(asked.lock().unwrap().len(), 2);

    let refused = answer(&rig, "UPDATE_MAIL", json!({"noDraftAdd": "  "})).await;
    assert_eq!(refused["type"], "ERROR");
}
