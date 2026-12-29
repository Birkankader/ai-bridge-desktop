use super::*;

/// A computer with no such inbox: what every test gets unless it puts another in.
pub(crate) struct NoInbox;

#[async_trait]
impl InboxReader for NoInbox {
    fn supported(&self) -> bool {
        false
    }
    async fn read(&self, _: ReadRequest) -> Result<Inbox, String> {
        Ok(Inbox::Closed)
    }
    async fn reread(&self, _: Vec<String>) -> Result<Option<Reread>, String> {
        Ok(None)
    }
    async fn open(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    async fn reply(&self, _: &str, _: &str) -> Result<bool, String> {
        Ok(false)
    }
}

const HOUR: i64 = 60 * 60 * 1000;

fn mail_in(home: &Path) -> Mail {
    Mail::new(&Paths::new(home), Arc::new(NoInbox))
}

fn on(mail: &Mail) -> u64 {
    mail.update(MailUpdate {
        enabled: Some(true),
        every_minutes: None,
    })
    .unwrap();
    mail.begin().expect("mail is on")
}

fn incoming(id: &str, received: i64) -> Incoming {
    Incoming {
        id: id.into(),
        received,
        from: format!("Sender {id}"),
        subject: format!("Subject {id}"),
        body: "THE TEXT OF THE MAIL".into(),
        ..Incoming::default()
    }
}

fn asks() -> Option<Judged> {
    Some(Judged {
        summary: "A question".into(),
        needs_reply: true,
        ask: "Say yes".into(),
        due: "Friday".into(),
    })
}

fn listed(id: &str, answered: bool) -> Listed {
    Listed {
        id: id.into(),
        answered,
    }
}

fn waiting(mail: &Mail) -> u64 {
    mail.view()["waiting"].as_u64().unwrap()
}

fn ids(mail: &Mail) -> Vec<String> {
    mail.view()["mails"]
        .as_array()
        .unwrap()
        .iter()
        .map(|mail| mail["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn mail_is_off_until_it_is_turned_on_and_off_deletes_what_was_read() {
    let home = tempfile::tempdir().unwrap();
    let dir = Paths::new(home.path()).data_dir();
    let mail = mail_in(home.path());
    assert_eq!(mail.view()["enabled"], false);
    assert_eq!(mail.view()["status"]["phase"], "off");
    assert_eq!((mail.begin(), mail.next_check()), (None, None));

    let round = on(&mail);
    let now = crate::time::now_millis();
    let request = mail.request(30, now);
    assert!(
        (now - request.since - FIRST_LOOK).abs() < HOUR,
        "the first read goes back a day"
    );
    assert_eq!(
        mail.next_check(),
        Some(Duration::from_secs(DEFAULT_EVERY * 60))
    );
    let new = [incoming("A", now)];
    mail.record(round, &new, &[asks()], &HashSet::new());
    assert!(dir.join(DIGEST_FILE_NAME).exists());
    assert_eq!(waiting(&mail), 1);

    mail.update(MailUpdate {
        enabled: Some(false),
        every_minutes: None,
    })
    .unwrap();
    assert!(!dir.join(DIGEST_FILE_NAME).exists());
    assert_eq!((waiting(&mail), ids(&mail).len()), (0, 0));
    // The check that was running then writes nothing.
    assert!(mail
        .record(round, &new, &[asks()], &HashSet::new())
        .is_empty());
    assert!(!mail.set_phase(round, Phase::Ok));
    assert!(!dir.join(DIGEST_FILE_NAME).exists());
}

#[test]
fn what_was_read_is_there_after_a_restart_without_the_text_of_any_mail() {
    let home = tempfile::tempdir().unwrap();
    let now = crate::time::now_millis();
    {
        let mail = mail_in(home.path());
        let round = on(&mail);
        let mails = [incoming("A", now - HOUR), incoming("B", now)];
        let waits = mail.record(
            round,
            &mails,
            &[asks(), asks()],
            &HashSet::from(["B".into()]),
        );
        assert_eq!(waits.len(), 1, "B was answered before it was read");
        assert!(mail.set_phase(round, Phase::Ok));
    }
    let mail = mail_in(home.path());
    assert_eq!(ids(&mail), ["B", "A"], "newest first");
    assert_eq!(waiting(&mail), 1);
    assert!(mail.view()["status"]["checkedAt"].is_i64());
    assert_eq!(mail.request(30, now).known.len(), 2);
    let file = Paths::new(home.path()).data_dir().join(DIGEST_FILE_NAME);
    let saved = std::fs::read_to_string(file).unwrap();
    assert!(!saved.contains("THE TEXT"), "{saved}");
}

#[test]
fn an_answer_a_click_or_a_mail_that_left_the_inbox_ends_the_wait() {
    let home = tempfile::tempdir().unwrap();
    let mail = mail_in(home.path());
    let round = on(&mail);
    let now = crate::time::now_millis();
    let mails = [
        incoming("A", now - 1),
        incoming("B", now - 2),
        incoming("C", now - 3),
    ];
    mail.record(round, &mails, &[asks(), asks(), asks()], &HashSet::new());
    assert_eq!(waiting(&mail), 3);
    // A list that does not reach back all the way says nothing of what is not on it.
    mail.note_listed(round, &[listed("A", true)], true, now);
    assert_eq!(waiting(&mail), 2);
    mail.note_listed(round, &[listed("A", true), listed("B", false)], false, now);
    assert_eq!(waiting(&mail), 1);
    mail.set_done("B", true).unwrap();
    assert_eq!(waiting(&mail), 0);
    mail.set_done("B", false).unwrap();
    assert_eq!(waiting(&mail), 1);
    assert!(mail.set_done("Z", true).is_err());
    // Back in the inbox: it waits again.
    mail.note_listed(round, &[listed("B", false), listed("C", false)], false, now);
    assert_eq!(waiting(&mail), 2);
}

#[test]
fn an_old_mail_leaves_the_list_and_is_not_read_again() {
    let home = tempfile::tempdir().unwrap();
    let mail = mail_in(home.path());
    let round = on(&mail);
    let now = crate::time::now_millis();
    mail.record(round, &[incoming("A", now)], &[asks()], &HashSet::new());
    let later = now + KEEP + HOUR;
    mail.note_listed(round, &[listed("A", false)], false, later);
    assert!(ids(&mail).is_empty());
    assert!(mail
        .take_fresh(round, vec![incoming("A", now)], later)
        .is_empty());
}

#[test]
fn a_private_mail_is_listed_and_never_given_to_a_model() {
    let home = tempfile::tempdir().unwrap();
    let mail = mail_in(home.path());
    let round = on(&mail);
    let now = crate::time::now_millis();
    let private = Incoming {
        private: true,
        ..incoming("P", now)
    };
    let open = mail.take_fresh(round, vec![private, incoming("A", now - 1)], now);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, "A");
    assert_eq!(ids(&mail), ["P"]);
    let view = mail.view();
    assert_eq!(view["mails"][0]["private"], true);
    assert!(view["mails"][0]["summary"].is_null());
    assert_eq!(waiting(&mail), 0);
}

#[test]
fn a_mail_the_model_says_nothing_of_is_asked_about_three_times_and_then_listed() {
    let home = tempfile::tempdir().unwrap();
    let mail = mail_in(home.path());
    let round = on(&mail);
    let mails = [incoming("A", crate::time::now_millis())];
    for _ in 1..MAX_TRIES {
        mail.record(round, &mails, &[None], &HashSet::new());
        assert!(ids(&mail).is_empty());
    }
    mail.record(round, &mails, &[None], &HashSet::new());
    assert_eq!(ids(&mail), ["A"]);
}

#[test]
fn a_file_that_cannot_be_read_means_off_and_is_kept_when_it_is_replaced() {
    let home = tempfile::tempdir().unwrap();
    let dir = Paths::new(home.path()).data_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(FILE_NAME), "{ enabled: yes").unwrap();
    std::fs::write(dir.join(DIGEST_FILE_NAME), "not json").unwrap();
    let mail = mail_in(home.path());
    assert_eq!(mail.view()["enabled"], false);
    assert_eq!(mail.view()["notice"], NOTICE);
    assert_eq!(
        std::fs::read_to_string(dir.join(FILE_NAME)).unwrap(),
        "{ enabled: yes",
        "left as it is"
    );
    assert!(dir.join("mail-digest.json.bad").exists());
    on(&mail);
    assert_eq!(
        std::fs::read_to_string(dir.join("mail.json.bad")).unwrap(),
        "{ enabled: yes"
    );
    assert!(mail.view()["notice"].is_null());
}

#[test]
fn how_often_is_kept_and_checked_and_a_closed_outlook_is_looked_for_sooner() {
    let home = tempfile::tempdir().unwrap();
    let mail = mail_in(home.path());
    for wrong in [0, 4, 241] {
        assert!(mail
            .update(MailUpdate {
                enabled: None,
                every_minutes: Some(wrong),
            })
            .is_err());
    }
    let round = on(&mail);
    mail.update(MailUpdate {
        enabled: Some(true),
        every_minutes: Some(60),
    })
    .unwrap();
    assert_eq!(
        mail.begin(),
        Some(round),
        "it was on already: nothing starts afresh"
    );
    assert_eq!(mail.next_check(), Some(Duration::from_secs(60 * 60)));
    mail.set_phase(round, Phase::NoOutlook);
    assert_eq!(mail.next_check(), Some(CLOSED_RETRY));
    assert_eq!(mail_in(home.path()).view()["everyMinutes"], 60);
}
