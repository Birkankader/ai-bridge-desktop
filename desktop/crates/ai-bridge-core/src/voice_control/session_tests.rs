use super::hands::{Hands, Seen};
use super::mind::{read_reply, Mind, Reply, StepSender, Used};
use super::session::{Outside, Session};
use super::speech::{Fit, Reader};
use super::store::Store;
use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A desktop that only writes down what it was asked.
struct FakeHands {
    calls: Mutex<Vec<(String, Value)>>,
    look: Mutex<Value>,
    fails: Mutex<Vec<String>>,
}

#[async_trait]
impl Hands for FakeHands {
    async fn call(&self, tool: &str, arguments: Value) -> Result<Seen, String> {
        self.calls
            .lock()
            .unwrap()
            .push((tool.to_owned(), arguments.clone()));
        let kind = arguments["do"].as_str().unwrap_or(tool);
        if self.fails.lock().unwrap().iter().any(|f| f == kind) {
            return Err(format!("{kind} does not work"));
        }
        if let (true, Some(id)) = (kind == "click", arguments["element"].as_u64()) {
            let mut look = self.look.lock().unwrap();
            let clicked = &mut look["elements"][id as usize];
            if clicked["toggle"].is_string() && clicked["stuck"].is_null() {
                clicked["toggle"] = json!(if clicked["toggle"] == "on" {
                    "off"
                } else {
                    "on"
                });
            }
        }
        Ok(Seen {
            data: match tool {
                "look" | "glance" => self.look.lock().unwrap().clone(),
                "has_app" => json!({ "found": arguments["name"].as_array()
                    .and_then(|names| names.iter().find(|name| *name == "outlook")) }),
                "page" => json!({ "url": self.look.lock().unwrap()["page"] }),
                "app_names" => json!({ "names": ["Outlook (classic)", "Uninstall Zeplin"] }),
                "one_window" if arguments["on"] == true => json!({ "window": "Mail" }),
                "read" => json!({ "text": "Teklif 3 Ocak'ta biter.", "more": true }),
                _ => json!({ "said": "ok" }),
            },
            picture: (arguments["picture"] == true).then(|| "data:image/jpeg;base64,AA".into()),
        })
    }
    fn release(&self) {
        self.calls
            .lock()
            .unwrap()
            .push(("release".into(), json!({})));
    }
}

/// A model that says what it was told to, one reply after another.
#[derive(Default)]
struct FakeMind {
    replies: Mutex<VecDeque<Value>>,
    asked: Mutex<Vec<Vec<Value>>>,
    slow: AtomicBool,
    /// What it answers when asked for words alone, one after another; `NO` after those.
    words: Mutex<VecDeque<&'static str>>,
}

#[async_trait]
impl Mind for Arc<FakeMind> {
    fn sees(&self) -> bool {
        true
    }
    async fn say(&self, _: &str, _: Vec<Value>, _: Arc<AtomicBool>) -> Result<String, String> {
        Ok(self
            .words
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or("NO")
            .into())
    }
    fn name(&self) -> String {
        "fake".into()
    }
    fn used(&self) -> Used {
        let asked = self.asked.lock().unwrap().len() as u64;
        Used {
            read: asked * 900,
            written: asked * 100,
        }
    }
    async fn reply(
        &self,
        _: &str,
        messages: Vec<Value>,
        steps: StepSender,
        cancel: Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        self.asked.lock().unwrap().push(messages);
        while self.slow.load(Ordering::Relaxed) {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let next = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(json!("I have nothing to say."));
        if let Some(text) = next.as_str() {
            return Ok(read_reply(json!({ "role": "assistant", "content": text })));
        }
        // `early` is what comes of a card while it is still written.
        for list in ["early", "steps"] {
            for step in next[list].as_array().into_iter().flatten() {
                let _ = steps.send((0, step.clone()));
            }
        }
        let (name, arguments) = match next["tool"].as_str() {
            Some(name) => (name.to_owned(), next["arguments"].clone()),
            None => ("act".to_owned(), next),
        };
        Ok(read_reply(
            json!({ "role": "assistant", "content": "", "tool_calls": [
                { "id": "c1", "type": "function", "function": { "name": name, "arguments": arguments.to_string() } }
            ]}),
        ))
    }
}

struct App {
    notified: Mutex<Vec<String>>,
    mind: Arc<FakeMind>,
    handed: Mutex<Vec<String>>,
    closed: AtomicBool,
    /// The live lines that were opened, when there is a live model.
    live: AtomicBool,
    lines: Mutex<Vec<Arc<FakeLine>>>,
    /// What the next lines say they heard.
    heard: Mutex<Option<String>>,
    hushed: AtomicBool,
    /// How often the card was opened or taken away.
    cards: AtomicUsize,
}

/// A line to a model that hears: the replies are `FakeMind`'s.
struct FakeLine {
    mind: Arc<FakeMind>,
    instructions: String,
    sound: Mutex<Vec<u8>>,
    watched: Mutex<Vec<(String, bool)>>,
    heard: Option<String>,
}

#[async_trait]
impl Mind for Arc<FakeLine> {
    fn sees(&self) -> bool {
        true
    }
    async fn say(&self, _: &str, _: Vec<Value>, _: Arc<AtomicBool>) -> Result<String, String> {
        Err("not in writing".into())
    }
    fn name(&self) -> String {
        "live".into()
    }
    fn used(&self) -> Used {
        self.mind.used()
    }
    async fn reply(
        &self,
        session: &str,
        messages: Vec<Value>,
        steps: StepSender,
        cancel: Arc<AtomicBool>,
    ) -> Result<Reply, String> {
        let mut reply = self.mind.reply(session, messages, steps, cancel).await?;
        if reply.text == "BROKEN" {
            return Err("the line broke".into());
        }
        reply.spoken = !reply.text.is_empty();
        Ok(reply)
    }
    fn hears(&self) -> bool {
        true
    }
    fn hear(&self, pcm: &[u8]) {
        self.sound.lock().unwrap().extend_from_slice(pcm);
    }
    fn watch(&self, text: &str, picture: Option<&str>) {
        let seen = (text.to_owned(), picture.is_some());
        self.watched.lock().unwrap().push(seen);
    }
    fn heard(&self) -> Option<String> {
        self.heard.clone()
    }
}

#[async_trait]
impl Outside for App {
    fn live(&self) -> bool {
        self.live.load(Ordering::Relaxed)
    }
    fn open_line(&self, instructions: &str) -> Result<Arc<dyn Mind>, String> {
        let line = Arc::new(FakeLine {
            mind: self.mind.clone(),
            instructions: instructions.into(),
            sound: Mutex::default(),
            watched: Mutex::default(),
            heard: self.heard.lock().unwrap().clone(),
        });
        self.lines.lock().unwrap().push(line.clone());
        Ok(Arc::new(line))
    }
    fn hush(&self) {
        self.hushed.store(true, Ordering::Relaxed);
    }
    fn mind(&self) -> Result<Arc<dyn Mind>, String> {
        Ok(Arc::new(Arc::clone(&self.mind)))
    }
    fn sees(&self) -> bool {
        true
    }
    fn changed(&self, _: Value) {}
    async fn hand_off(&self, task: &str) -> Result<(), String> {
        self.handed.lock().unwrap().push(task.into());
        Ok(())
    }
    fn recording_file(&self) -> Result<PathBuf, String> {
        Ok("recording.mp4".into())
    }
    fn hearing(&self) -> Result<String, String> {
        Err("no speech model".into())
    }
    fn notify(&self, text: &str) {
        self.notified.lock().unwrap().push(text.into());
    }
    fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }
    fn card_changed(&self) {
        self.cards.fetch_add(1, Ordering::Relaxed);
    }
    fn sites(&self) -> Vec<(String, String)> {
        vec![("Bitbucket".into(), "https://git.example.com".into())]
    }
}

struct Rig {
    session: Arc<Session>,
    hands: Arc<FakeHands>,
    app: Arc<App>,
    store: Arc<Store>,
    _dir: tempfile::TempDir,
}

fn rig(replies: Vec<Value>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let hands = Arc::new(FakeHands {
        calls: Mutex::default(),
        fails: Mutex::default(),
        look: Mutex::new(json!({
            "shot":{"width":1280,"height":800},"display":1,"displays":1,"readable":true,
            "window":{"title":"Mail","process":"mail"},
            "elements":[
                {"id":0,"kind":"control","role":"Button","name":"Gönder","x":10,"y":10,"width":80,"height":30},
                {"id":1,"kind":"control","role":"Button","name":"Sil","x":110,"y":10,"width":80,"height":30},
                {"id":2,"kind":"control","role":"Button","name":"Ayarlar","x":210,"y":10,"width":80,"height":30},
                {"id":3,"kind":"control","role":"Button","name":"Ek","x":310,"y":10,"width":80,"height":30},
                {"id":4,"kind":"control","role":"Button","name":"Ek","x":410,"y":10,"width":80,"height":30},
            ],
        })),
    });
    let app = Arc::new(App {
        notified: Mutex::default(),
        mind: Arc::new(FakeMind {
            replies: Mutex::new(replies.into()),
            ..FakeMind::default()
        }),
        handed: Mutex::default(),
        closed: AtomicBool::new(false),
        live: AtomicBool::new(false),
        lines: Mutex::default(),
        heard: Mutex::default(),
        hushed: AtomicBool::new(false),
        cards: AtomicUsize::new(0),
    });
    let store = Arc::new(Store::new(dir.path()));
    Rig {
        session: Session::new(hands.clone(), app.clone(), store.clone()),
        hands,
        app,
        store,
        _dir: dir,
    }
}

impl Rig {
    fn say(&self, text: &str) -> bool {
        self.said_ago(text, Duration::ZERO)
    }

    /// Words of the user, who spoke them so long ago.
    fn said_ago(&self, text: &str, ago: Duration) -> bool {
        let then = Instant::now() - ago;
        self.session.hear(text, true, then, then)
    }

    async fn until(&self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..1_000 {
            let view = self.session.view();
            if done(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("{what}: {}", self.session.view());
    }

    async fn idle(&self) -> Value {
        self.until("idle", |v| v["phase"] == "idle").await
    }

    async fn asked(&self) -> Value {
        self.until("a question", |v| v["question"].is_object())
            .await
    }

    fn acts(&self) -> Vec<Value> {
        self.hands
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(tool, _)| tool == "act")
            .map(|(_, arguments)| arguments.clone())
            .collect()
    }

    fn requests(&self) -> Vec<Vec<Value>> {
        self.app.mind.asked.lock().unwrap().clone()
    }

    /// Speaks to a model that hears; `words` when speech-to-text was as fast.
    fn speak(&self, sound: &[u8], words: Option<&str>) -> bool {
        self.session.voice_begins();
        self.session.voice_goes_on(sound);
        self.session.voice_ends(words, Instant::now())
    }

    fn live(replies: Vec<Value>, heard: Option<&str>) -> Self {
        let rig = rig(replies);
        rig.app.live.store(true, Ordering::Relaxed);
        *rig.app.heard.lock().unwrap() = heard.map(str::to_owned);
        rig
    }

    fn lines(&self) -> Vec<Arc<FakeLine>> {
        self.app.lines.lock().unwrap().clone()
    }

    fn mode(&self, mode: &str) {
        self.store
            .patch(json!({ "mode": mode }).as_object().unwrap())
            .unwrap();
    }
}

fn notes(view: &Value) -> Vec<String> {
    view["log"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["code"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn an_everyday_command_runs_with_no_model() {
    let rig = rig(vec![]);
    assert!(rig.say("Ayarlar düğmesine tıkla ve merhaba yaz"));
    rig.idle().await;
    assert_eq!(
        rig.acts(),
        [
            json!({"do":"click","element":2}),
            json!({"do":"type","text":"merhaba"})
        ]
    );
    assert!(rig.requests().is_empty());
}

#[tokio::test]
async fn the_rest_goes_to_the_model_and_ends_with_its_words() {
    let rig = rig(vec![
        json!({"steps":[{"do":"open_app","name":"Notepad","effect":"none"}]}),
        json!({"steps":[{"do":"type","text":"liste","effect":"none"}],"finish":"Yazdım."}),
    ]);
    rig.say("alışveriş listesi hazırla");
    let view = rig.idle().await;
    assert_eq!(view["answer"], "Yazdım.");
    // The effect is the app's, not the helper's.
    assert_eq!(rig.acts()[1], json!({"do":"type","text":"liste"}));
    let requests = rig.requests();
    assert_eq!(requests.len(), 2);
    // Only the newest look carries a picture.
    let pictures = requests[1]
        .iter()
        .filter(|m| m["content"].is_array())
        .count();
    assert_eq!(pictures, 1);
    // What was said before is known in the next command.
    rig.say("ne yazdın sen oraya");
    rig.idle().await;
    let last = rig.requests().pop().unwrap();
    assert!(last.iter().any(|m| m["content"] == "Yazdım."));
}

#[tokio::test]
async fn a_summary_is_a_card_that_the_user_copies_changes_and_closes() {
    let rig = rig(vec![
        json!({"early":[{"do":"card","title":"Teklif","text":"**Ali** yanıt","writing":true}],
            "steps":[{"do":"card","title":"Teklif","text":"**Ali** yanıt bekliyor."}],"finish":"Özet ekranda."}),
        json!({"steps":[{"do":"card","title":"Teklif","text":"Ali bekliyor."}],"finish":"Kısalttım."}),
    ]);
    rig.say("bu yazışmayı özetler misin");
    let view = rig.idle().await;
    assert_eq!(
        view["card"],
        json!({"id":1,"title":"Teklif","text":"**Ali** yanıt bekliyor.","writing":false})
    );
    assert_eq!(view["answer"], "Özet ekranda.");
    assert!(rig.acts().is_empty(), "it touches no program");
    assert_eq!(rig.app.cards.load(Ordering::Relaxed), 1);

    rig.say("özeti kopyala");
    rig.idle().await;
    let copied = rig.hands.calls.lock().unwrap().last().unwrap().clone();
    assert_eq!(
        copied,
        (
            "copy_text".to_owned(),
            json!({ "text": "Teklif\n\nAli yanıt bekliyor." })
        )
    );

    rig.say("bunu biraz kısaltır mısın");
    let view = rig.idle().await;
    assert_eq!(view["card"]["id"], 2);
    let told = json!(rig.requests().pop().unwrap()).to_string();
    assert!(told.contains("<card>\\n**Ali** yanıt bekliyor."), "{told}");

    rig.say("kartı kapat");
    assert!(rig.idle().await["card"].is_null());
    assert_eq!(rig.requests().len(), 2, "closing it needs no model");
    assert_eq!(rig.app.cards.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn the_whole_text_of_a_window_is_read_before_it_is_summarized() {
    let rig = rig(vec![
        json!({"steps":[{"do":"read_window"}]}),
        json!({"steps":[{"do":"card","title":"Teklif","text":"3 Ocak'ta biter."}],"finish":"Hazır."}),
    ]);
    rig.say("bu sayfayı özetler misin");
    let view = rig.idle().await;
    assert_eq!(view["card"]["text"], "3 Ocak'ta biter.");
    let told = json!(rig.requests().pop().unwrap()).to_string();
    assert!(told.contains("Teklif 3 Ocak'ta biter."), "{told}");
    assert!(told.contains("It goes on"), "{told}");
}

#[tokio::test]
async fn an_answer_too_long_to_hear_is_a_card_also_when_the_model_did_not_think_of_one() {
    let long = format!(
        "Üç konu var. {}",
        "Bu konu uzun uzun anlatılıyor. ".repeat(20)
    );
    let rig = rig(vec![json!({ "finish": long }), json!("Evet, öyle.")]);
    rig.say("bu sayfada neler anlatılıyor");
    let view = rig.idle().await;
    assert_eq!(view["answer"], "Üç konu var.");
    assert_eq!(view["card"]["text"], long.trim());
    // A later short answer is the latest one; the card stays for the user to close.
    rig.say("emin misin peki sen buna");
    assert!(rig.idle().await["card"].is_object());
    rig.say("yanıtı kopyala");
    rig.idle().await;
    let copied = rig.hands.calls.lock().unwrap().last().unwrap().1.clone();
    assert_eq!(copied, json!({ "text": "Evet, öyle." }));
}

#[tokio::test]
async fn a_card_closed_while_it_is_written_stays_closed() {
    let rig = rig(vec![]);
    let card = json!({"do":"card","title":"Teklif","text":"Ali"});
    rig.session.write_card(&card, true).unwrap();
    assert!(rig.session.close_card());
    rig.session.write_card(&card, true).unwrap();
    assert!(rig
        .session
        .write_card(&card, false)
        .unwrap()
        .contains("closed"));
    assert!(!rig.session.has_card() && !rig.session.close_card());
    // The next one is another card.
    rig.session.write_card(&card, false).unwrap();
    assert!(rig.session.has_card());
    rig.session.end();
    assert!(!rig.session.has_card());
}

#[tokio::test]
async fn a_text_said_with_a_pause_in_it_is_typed_whole() {
    let typed = json!([{"do":"type","text":"Merhaba, adım Serkan. Nasılsınız"}]);
    // The model still thinks about the first half: it is asked no more and says nothing.
    let rig = rig(vec![json!("Memnun oldum.")]);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.say("Merhaba, adım Serkan.");
    while rig.requests().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    rig.say("Nasılsınız yaz?");
    let view = rig.idle().await;
    assert_eq!(json!(rig.acts()), typed);
    assert!(!view["log"].to_string().contains("Memnun"));
    assert_eq!(rig.requests().len(), 1);

    // It answered already.
    let rig = self::rig(vec![json!("Memnun oldum.")]);
    rig.say("Merhaba, adım Serkan.");
    rig.idle().await;
    rig.say("Nasılsınız yaz?");
    rig.idle().await;
    assert_eq!(json!(rig.acts()), typed);
}

#[tokio::test]
async fn words_of_their_own_are_not_taken_into_a_text() {
    let typed = json!({"do":"type","text":"nasılsınız"});
    // Said long before.
    let rig = rig(vec![json!("Memnun oldum.")]);
    rig.said_ago("Merhaba, adım Serkan.", Duration::from_secs(10));
    rig.idle().await;
    rig.say("nasılsınız yaz");
    rig.idle().await;
    assert_eq!(rig.acts(), [typed.clone()]);

    // Something was done for them.
    let step = json!({"do":"open_app","name":"Notepad","effect":"none"});
    let rig = self::rig(vec![json!({"steps":[step],"finish":"Açtım."})]);
    rig.say("bana yazı yazacak bir yer bul");
    rig.idle().await;
    rig.say("nasılsınız yaz");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 2);
    assert_eq!(rig.acts()[1], typed);
}

#[tokio::test]
async fn the_model_is_not_asked_past_the_users_limit() {
    let step = json!({"steps":[{"do":"keys","keys":"tab","effect":"none"}]});
    let rig = rig(vec![step.clone(), step.clone(), step]);
    let limit = json!({ "tokenLimit": 2_000 });
    rig.store.patch(limit.as_object().unwrap()).unwrap();
    rig.say("bana bir şeyler hazırla");
    let view = rig.idle().await;
    assert_eq!((rig.requests().len(), &view["tokens"]), (2, &json!(2_000)));
    assert!(view["log"].to_string().contains("token_limit"));
    rig.said_ago("bana başka bir şey hazırla", Duration::from_secs(10));
    rig.idle().await;
    assert_eq!(rig.requests().len(), 2);
    // What needs no model still works.
    rig.say("merhaba yaz");
    rig.idle().await;
    assert_eq!(rig.acts().last().unwrap()["text"], "merhaba");
}

#[tokio::test]
async fn a_limit_in_money_holds_by_the_users_prices() {
    let step = json!({"steps":[{"do":"keys","keys":"tab","effect":"none"}]});
    let rig = rig(vec![step.clone(), step.clone(), step]);
    assert_eq!(rig.session.view()["cost"], Value::Null);
    // A request costs 0.9 + 0.5 thousandths, so the second one passes the limit.
    let limit = json!({ "priceRead": 1, "priceWritten": 5, "costLimit": 0.002 });
    rig.store.patch(limit.as_object().unwrap()).unwrap();
    rig.say("bana bir şeyler hazırla");
    let view = rig.idle().await;
    assert_eq!(rig.requests().len(), 2);
    assert!((view["cost"].as_f64().unwrap() - 0.0028).abs() < 1e-9);
    assert!(view["log"].to_string().contains("token_limit"));
}

#[tokio::test]
async fn a_note_is_kept_for_the_program_in_front() {
    let rig = rig(vec![json!("Tamam.")]);
    rig.hands.look.lock().unwrap()["window"]["process"] = json!("EXCEL");
    rig.say("bu programda şunu hatırla tarihleri gün ay yıl yaz");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"remembered_here".to_owned()));
    let kept = rig.store.config().memories;
    assert_eq!(kept[0].app.as_deref(), Some("EXCEL"));
    rig.say("tabloya bugünün satırını ekle");
    rig.idle().await;
    let asked = serde_json::to_string(&rig.requests()).unwrap();
    assert!(asked.contains("for this program") && asked.contains("tarihleri gün ay yıl yaz"));
}

#[tokio::test]
async fn the_screen_to_look_at_is_chosen_when_there_is_one() {
    let rig = rig(vec![]);
    rig.hands.look.lock().unwrap()["displays"] = json!(2);
    rig.say("ikinci ekrana bak");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"screen".to_owned()));
    assert_eq!(rig.store.config().display, 2);
    let calls = rig.hands.calls.lock().unwrap().clone();
    assert!(calls
        .iter()
        .any(|(name, args)| name == "setup" && args["display"] == 2));
    rig.say("üçüncü ekrana bak");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"screen_missing".to_owned()));
    assert_eq!(rig.store.config().display, 2);
}

#[tokio::test]
async fn an_app_that_is_not_there_is_the_models_with_what_happened() {
    let rig = rig(vec![json!("Bulamadım.")]);
    rig.hands.fails.lock().unwrap().push("open_app".into());
    rig.say("Zambak'ı aç");
    assert_eq!(rig.idle().await["answer"], "Bulamadım.");
    let told = rig.requests()[0].last().unwrap()["content"][0]["text"].to_string();
    assert!(told.contains("open_app does not work"), "{told}");
}

#[tokio::test]
async fn sending_asks_and_a_spoken_yes_is_enough_but_not_for_deleting() {
    let rig = rig(vec![
        json!({"steps":[{"do":"click","element":0}],"finish":"Gitti."}),
        json!({"steps":[{"do":"click","element":1}],"finish":"Silindi."}),
    ]);
    rig.say("bunu Ayşe için yolla gitsin");
    let question = rig.asked().await["question"].clone();
    assert_eq!(question["effect"], "sends");
    // Words that began before the question do not answer it.
    rig.session.hear(
        "evet",
        true,
        Instant::now() - Duration::from_secs(5),
        Instant::now(),
    );
    assert!(rig.acts().is_empty());
    rig.say("evet");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);

    rig.say("şimdi eskisini de ortadan kaldır");
    let question = rig.asked().await["question"].clone();
    assert_eq!(question["clickOnly"], true);
    rig.say("evet");
    let view = rig.session.view();
    assert!(notes(&view).contains(&"needs_click".to_owned()));
    assert!(view["question"].is_object());
    // An old button answers nothing.
    assert!(!rig.session.answer(Some(1), true));
    assert!(rig.session.answer(question["id"].as_u64(), true));
    rig.idle().await;
    assert_eq!(rig.acts().len(), 2);
}

#[tokio::test]
async fn a_no_leaves_the_step_and_the_rest_out() {
    let rig = rig(vec![
        json!({"steps":[{"do":"click","element":0},{"do":"keys","keys":"escape"}],"finish":"Gitti."}),
        json!("Göndermedim."),
    ]);
    rig.say("bunu Ayşe için yolla gitsin");
    rig.asked().await;
    rig.say("hayır");
    assert_eq!(rig.idle().await["answer"], "Göndermedim.");
    assert!(rig.acts().is_empty());
}

#[tokio::test]
async fn deleting_by_name_still_needs_a_click_and_sending_by_name_does_not_ask() {
    let rig = rig(vec![]);
    rig.say("Gönder'e tıkla");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
    rig.say("Sil'e tıkla");
    let question = rig.asked().await["question"].clone();
    rig.session.answer(question["id"].as_u64(), false);
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
}

#[tokio::test]
async fn stop_ends_everything_at_once() {
    let rig = rig(vec![json!("never")]);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.say("uzun bir işe başla bakalım");
    rig.say("sonra takvimi aç");
    assert_eq!(rig.session.view()["queue"].as_array().unwrap().len(), 1);
    rig.say("dur");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"stopped".to_owned()));
    assert!(view["queue"].as_array().unwrap().is_empty());
    assert!(rig
        .hands
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(tool, _)| tool == "release"));
}

#[tokio::test]
async fn new_words_steer_the_work_and_later_ones_wait() {
    let rig = rig(vec![json!("Mavi yaptım."), json!("Takvim açık.")]);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.say("arka planı kırmızı yap");
    rig.until("a request", |_| rig.requests().len() == 1).await;
    rig.say("sonra takvimde yarına bak");
    rig.say("yok mavi olsun");
    rig.until("a second request", |_| rig.requests().len() == 2)
        .await;
    rig.app.mind.slow.store(false, Ordering::Relaxed);
    let view = rig.idle().await;
    let said = rig.requests()[1].iter().any(|m| {
        m["content"]
            .as_str()
            .is_some_and(|t| t.contains("mavi olsun"))
    });
    assert!(said);
    assert_eq!(view["answer"], "Takvim açık.");
}

#[tokio::test]
async fn the_users_hand_on_the_mouse_wins() {
    let rig = rig(vec![
        json!({"steps":[{"do":"click","element":2}],"finish":"Oldu."}),
        json!("Baktım, tamam."),
    ]);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.say("ayarlardan sesi kapatıver");
    rig.until("a request", |_| rig.requests().len() == 1).await;
    rig.session
        .user_did(&json!({"kind":"click","x":1,"y":1,"button":"left"}));
    rig.app.mind.slow.store(false, Ordering::Relaxed);
    rig.until("yielding", |v| v["phase"] == "yielding").await;
    assert!(rig.acts().is_empty());
    // Still again: it looks anew before it goes on, and the old click is not made.
    assert_eq!(rig.idle().await["answer"], "Baktım, tamam.");
    assert!(rig.acts().is_empty());
}

#[tokio::test]
async fn the_modes_hold_whatever_the_model_does() {
    let click = json!({"steps":[{"do":"click","element":2}],"finish":"Tamam."});
    let rig = rig(vec![click.clone(), click.clone(), click]);
    rig.mode("dry");
    rig.say("ayarları benim için düzenle");
    rig.idle().await;
    rig.mode("show");
    rig.say("ayarları benim için düzenle");
    rig.idle().await;
    assert!(rig.acts().is_empty());
    assert!(rig
        .hands
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(tool, _)| tool == "show"));
    rig.mode("confirm");
    rig.say("ayarları benim için düzenle");
    rig.asked().await;
    rig.say("evet");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
}

#[tokio::test]
async fn two_controls_of_one_name_are_numbered_and_a_number_chooses() {
    let rig = rig(vec![]);
    rig.say("Ek'e tıkla");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"choose_number".to_owned()));
    assert_eq!(view["numbered"], true);
    rig.say("iki");
    rig.idle().await;
    assert_eq!(rig.acts(), [json!({"do":"click","element":4})]);
}

#[tokio::test]
async fn a_wake_word_keeps_talk_in_the_room_out() {
    let rig = rig(vec![]);
    rig.store
        .patch(json!({"wakeWord":"Bilgisayar"}).as_object().unwrap())
        .unwrap();
    assert!(!rig.say("aşağı kaydır"));
    assert!(rig.say("Bilgisayar, aşağı kaydır"));
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
    // The conversation goes on without it for a while, and typing never needs it.
    assert!(rig.say("yukarı kaydır"));
}

#[tokio::test]
async fn a_whole_command_needs_no_longer_pause() {
    let rig = rig(vec![]);
    for whole in ["dur", "aşağı kaydır", "Ayarlar'a tıkla", "scroll down"] {
        assert!(rig.session.complete(whole), "{whole}");
    }
    for open in ["merhaba yaz", "bana şunu", "sonra takvimi aç", "type hello"] {
        assert!(!rig.session.complete(open), "{open}");
    }
}

#[tokio::test]
async fn dictation_types_what_is_said() {
    let rig = rig(vec![]);
    rig.say("dikte başlat");
    rig.say("dur bakalım ne olacak");
    rig.idle().await;
    rig.say("dikteyi bitir");
    assert_eq!(
        rig.acts(),
        [json!({"do":"type","text":"dur bakalım ne olacak "})]
    );
    assert_eq!(rig.session.view()["dictating"], false);
}

#[tokio::test]
async fn a_routine_is_learned_by_watching_and_runs_by_name() {
    let rig = rig(vec![json!("Gerisini yaptım.")]);
    rig.say("öğren: rapor aç");
    rig.until("learning", |v| v["learning"].is_object()).await;
    for event in [
        json!({"kind":"click","button":"left","element":{"name":"Ayarlar","window":"Mail"}}),
        json!({"kind":"key","vk":0x48,"text":"h","modifiers":[]}),
        json!({"kind":"key","vk":0x49,"text":"i","modifiers":[]}),
        json!({"kind":"key","vk":0x51,"text":"@","modifiers":["ctrl","alt"]}),
        // A password: no letter of it is kept, as text or as a key.
        json!({"kind":"key","vk":0x58,"text":null,"modifiers":[],"element":{"password":true}}),
        json!({"kind":"key","vk":null,"text":null,"modifiers":[]}),
        json!({"kind":"key","vk":0x0D,"text":"\r","modifiers":[]}),
    ] {
        rig.session.user_did(&event);
    }
    rig.say("bitti");
    let routine = rig.store.config().routines[0].clone();
    assert_eq!(routine.name, "rapor aç");
    assert_eq!(routine.steps[1], json!({"do":"type","text":"hi@"}));
    rig.idle().await;
    rig.say("rapor aç");
    rig.idle().await;
    let acts = rig.acts();
    assert_eq!(acts.len(), 3, "{acts:?}");
    assert_eq!(acts[0]["element"], 2);
    // A control that is gone: the model goes on from there.
    rig.hands.look.lock().unwrap()["elements"] = json!([]);
    rig.say("rapor aç");
    assert_eq!(rig.idle().await["answer"], "Gerisini yaptım.");
}

#[tokio::test]
async fn long_work_is_handed_over_and_other_talk_is_left_alone() {
    let rig = rig(vec![
        json!({"tool":"hand_off","arguments":{"task":"Rust 2 üzerine rapor"}}),
        json!("Bir sohbet üzerinde çalışıyor."),
        json!({"tool":"ignore_speech","arguments":{}}),
    ]);
    rig.say("rust iki hakkında uzun bir rapor hazırlat");
    rig.idle().await;
    assert_eq!(*rig.app.handed.lock().unwrap(), ["Rust 2 üzerine rapor"]);
    rig.say("akşama ne yemek yapalım canım");
    let view = rig.idle().await;
    assert!(notes(&view).contains(&"not_for_me".to_owned()));
}

#[tokio::test]
async fn it_waits_for_words_on_the_screen() {
    let rig = rig(vec![
        json!({"steps":[{"do":"wait_for","text":"bitti","seconds":30}]}),
        json!("İndirme bitti."),
    ]);
    rig.say("indirme sonlanana kadar bekle, sonra özetle");
    rig.until("waiting", |v| v["phase"] == "waiting").await;
    // The user works on meanwhile.
    rig.session.user_did(&json!({"kind":"move"}));
    rig.hands.look.lock().unwrap()["window"]["title"] = json!("İndirme Bitti");
    assert_eq!(rig.idle().await["answer"], "İndirme bitti.");
}

#[tokio::test]
async fn it_looks_out_while_the_user_works_and_tells_them_once() {
    let rig = rig(vec![]);
    *rig.app.mind.words.lock().unwrap() = ["NO", "No.", "YES: İndirme bitti."].into();
    rig.say("İndirme bitince haber ver");
    let view = rig
        .until("told", |v| {
            v["watching"].is_null() && v["answer"] != "" && v["phase"] == "idle"
        })
        .await;
    assert_eq!(view["answer"], "İndirme bitti.");
    assert_eq!(*rig.app.notified.lock().unwrap(), ["İndirme bitti."]);
    assert!(notes(&view).contains(&"watching".to_owned()));
    // The computer was only looked at, never with the look the element ids are of.
    let calls = rig.hands.calls.lock().unwrap();
    assert!(calls.iter().all(|(tool, _)| tool == "glance"), "{calls:?}");
}

#[tokio::test]
async fn looking_out_ends_when_the_user_says_so() {
    for words in ["izlemeyi bırak", "dur"] {
        let rig = rig(vec![]);
        rig.say("tell me when the build is done");
        rig.until("watching", |v| v["watching"] == "the build is done")
            .await;
        rig.idle().await;
        rig.say(words);
        let view = rig.session.view();
        assert!(view["watching"].is_null(), "{words}");
        assert!(notes(&view).contains(&"watching_off".to_owned()));
    }
}

#[tokio::test]
async fn the_model_can_look_out_too() {
    let rig = rig(vec![
        json!({"tool":"watch","arguments":{"what":"Ayşe'den mail"}}),
        json!("Bakıyorum, gelince söylerim."),
    ]);
    rig.say("Ayşe yazarsa bir ses et");
    let view = rig.idle().await;
    assert_eq!(view["watching"], "Ayşe'den mail");
    rig.session.end();
    assert!(rig.session.view()["watching"].is_null());
}

#[tokio::test]
async fn it_closes_itself_when_told_to() {
    let closed = |rig: &Rig| rig.app.closed.load(Ordering::Relaxed);
    for words in ["Kendini kapat.", "Canon kapat.", "Sesle kontrolü kapat"] {
        let rig = rig(vec![]);
        rig.say(words);
        assert!(closed(&rig), "{words}");
        assert!(rig.acts().is_empty(), "{words}");
    }
    // Words of any kind that the model takes for it.
    let rig = rig(vec![json!({"tool":"close_voice_control","arguments":{}})]);
    rig.say("Seninle işim bitti, gidebilirsin");
    rig.until("closed", |_| closed(&rig)).await;
    assert!(rig.acts().is_empty());
}

#[tokio::test]
async fn it_keeps_to_one_window_until_it_may_leave() {
    let rig = rig(vec![]);
    rig.say("sadece bu pencereyi kullan");
    assert_eq!(rig.idle().await["oneWindow"], "Mail");
    rig.say("bütün pencereleri kullan");
    assert!(rig.idle().await["oneWindow"].is_null());
}

#[tokio::test]
async fn an_answer_is_copied_or_typed() {
    let rig = rig(vec![json!("Üç mail var.")]);
    rig.say("yanıtı kopyala");
    let view = rig.idle().await;
    assert_eq!(
        view["log"].as_array().unwrap().last().unwrap()["kind"],
        "error"
    );
    rig.say("kaç mail var burada söyler misin");
    rig.idle().await;
    rig.say("yanıtı kopyala");
    rig.idle().await;
    rig.say("yanıtı yaz");
    rig.idle().await;
    let calls = rig.hands.calls.lock().unwrap().clone();
    assert!(calls.contains(&("copy_text".into(), json!({"text":"Üç mail var."}))));
    assert_eq!(rig.acts(), [json!({"do":"type","text":"Üç mail var."})]);
}

#[tokio::test]
async fn a_written_routine_puts_the_words_in_its_blanks() {
    let rig = rig(vec![]);
    let routine = json!({ "id": "a", "name": "Not al", "createdAt": "", "commands": ["ayarlar düğmesine tıkla", "yaz {ne}"] });
    let patch = json!({ "routines": [routine] });
    rig.store.patch(patch.as_object().unwrap()).unwrap();
    assert!(!rig.session.complete("not al süt"));
    rig.say("Not al süt ve ekmek");
    rig.idle().await;
    assert_eq!(rig.acts()[1], json!({"do":"type","text":"süt ve ekmek"}));
    rig.say("not al");
    assert!(notes(&rig.idle().await).contains(&"words_missing".to_owned()));
    assert_eq!(rig.acts().len(), 2);
}

#[tokio::test]
async fn a_spoken_wait_only_lets_time_pass() {
    let rig = rig(vec![]);
    let began = std::time::Instant::now();
    rig.say("1 saniye bekle, sonra ayarlar düğmesine tıkla");
    rig.idle().await;
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert_eq!(rig.acts().len(), 1, "the helper knows no wait");
}

#[tokio::test]
async fn a_check_says_what_each_part_came_to() {
    let rig = rig(vec![]);
    rig.say("kendini kontrol et");
    let view = rig.idle().await;
    let check = view["log"].as_array().unwrap().last().unwrap();
    let part = |at: usize| {
        (
            check["parts"][at]["part"].clone(),
            check["parts"][at]["ok"].clone(),
        )
    };
    assert_eq!(check["kind"], "check");
    assert_eq!(part(0), (json!("hands"), json!(true)));
    assert_eq!(part(1), (json!("hearing"), json!(false)));
    assert_eq!(part(2), (json!("model"), json!(true)));
}

fn with(rig: &Rig, elements: &[Value]) {
    let mut look = rig.hands.look.lock().unwrap();
    let all = look["elements"].as_array_mut().unwrap();
    for element in elements {
        let mut element = element.clone();
        element["id"] = json!(all.len());
        element["kind"] = json!("control");
        for (key, value) in [("x", 10), ("y", 300), ("width", 80), ("height", 30)] {
            element[key] = json!(value);
        }
        all.push(element);
    }
}

#[tokio::test]
async fn a_field_a_box_and_a_drag_need_no_model() {
    let rig = rig(vec![]);
    with(
        &rig,
        &[
            json!({ "role": "Edit", "name": "Konu" }),
            json!({ "role": "Text", "name": "Konu başlığı" }),
            json!({ "role": "CheckBox", "name": "Bildirimler", "toggle": "off" }),
            json!({ "role": "CheckBox", "name": "Karanlık mod", "toggle": "on" }),
        ],
    );
    rig.say("Konu alanına yarınki toplantı yaz");
    rig.idle().await;
    rig.say("Bildirimler'i işaretle");
    rig.idle().await;
    // On already: nothing is clicked, and the user hears so.
    rig.say("Karanlık mod'u işaretle");
    assert!(notes(&rig.idle().await).contains(&"already".to_owned()));
    rig.say("Bildirimler'i Ayarlar'a sürükle");
    rig.idle().await;
    let acts = rig.acts();
    assert_eq!(acts.len(), 3, "{acts:?}");
    assert_eq!(acts[0]["do"], "type");
    assert_eq!(
        (&acts[0]["element"], &acts[0]["text"]),
        (&json!(5), &json!("yarınki toplantı"))
    );
    assert_eq!(
        (&acts[1]["do"], &acts[1]["element"]),
        (&json!("click"), &json!(7))
    );
    assert_eq!(
        (&acts[2]["element"], &acts[2]["to_element"]),
        (&json!(7), &json!(2))
    );
    assert!(rig.app.mind.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_password_field_is_left_to_the_user() {
    let rig = rig(vec![]);
    with(
        &rig,
        &[json!({ "role": "Edit", "name": "Parola", "password": true })],
    );
    rig.say("Parola alanına deneme yaz");
    assert!(notes(&rig.idle().await).contains(&"password".to_owned()));
    assert!(rig.acts().is_empty());
    assert!(rig.app.mind.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_box_that_stays_as_it_was_is_not_called_done() {
    let rig = rig(vec![json!({ "steps": [], "say": "It cannot be changed." })]);
    let stuck =
        json!({ "role": "CheckBox", "name": "Bildirimler", "toggle": "off", "stuck": true });
    with(&rig, &[stuck]);
    rig.say("Bildirimler'i işaretle");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
    assert!(!rig.app.mind.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_entry_is_chosen_once_its_menu_is_open() {
    let rig = rig(vec![]);
    with(&rig, &[json!({ "role": "MenuItem", "name": "Dosya" })]);
    rig.say("Dosya menüsünden Yazdır'ı seç");
    rig.until("the menu clicked", |_| rig.acts().len() == 1)
        .await;
    with(&rig, &[json!({ "role": "MenuItem", "name": "Yazdır" })]);
    rig.idle().await;
    let clicked: Vec<Value> = rig.acts().iter().map(|a| a["element"].clone()).collect();
    assert_eq!(clicked, [json!(5), json!(6)]);
}

#[tokio::test]
async fn it_scrolls_until_the_words_show_and_gives_up_at_the_end() {
    let rig = rig(vec![json!("Bulamadım.")]);
    rig.say("Kaynakça görünene kadar kaydır");
    // The same page after a scroll is its end: the model takes over.
    assert_eq!(rig.idle().await["answer"], "Bulamadım.");
    assert_eq!(rig.acts().len(), 1);
    with(
        &rig,
        &[json!({ "role": "Text", "name": "Kaynakça ve ekler" })],
    );
    rig.say("Kaynakça görünene kadar kaydır");
    rig.idle().await;
    rig.say("Kaynakça görünene kadar bekle");
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
}

fn said(view: &Value, kind: &str) -> Vec<Value> {
    let log = view["log"].as_array().unwrap().iter();
    log.filter(|e| e["kind"] == kind).cloned().collect()
}

#[tokio::test]
async fn an_empty_finish_ends_nothing_unless_the_user_heard_the_answer() {
    let step = json!({"steps":[{"do":"type","text":"liste","effect":"none"}],"finish":""});
    let rig = rig(vec![step, json!("Yazdım.")]);
    rig.say("bana bir alışveriş listesi hazırla");
    let view = rig.idle().await;
    assert_eq!(rig.requests().len(), 2);
    assert_eq!(view["answer"], "Yazdım.");
}

#[tokio::test]
async fn speech_goes_to_the_live_model_as_it_is_spoken() {
    let step = json!({"steps":[{"do":"type","text":"liste","effect":"none"}],"finish":""});
    let replies = vec![step, json!("Yazdım."), json!("Tamam.")];
    let rig = Rig::live(replies, Some("liste yaz"));
    assert!(rig.speak(&[1, 2, 3, 4], None));
    let view = rig.idle().await;
    let line = rig.lines()[0].clone();
    assert_eq!(*line.sound.lock().unwrap(), [1, 2, 3, 4]);
    assert!(line.instructions.contains("You hear the user yourself"));
    // The sound is in the conversation too, for a line that has to be opened again.
    let asked = rig.requests()[0].last().unwrap().clone();
    assert_eq!(asked["voice"], "AQIDBA==");
    assert!(asked["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("in the sound"));
    // What it heard is written where the speech was, and the next command knows of it.
    assert_eq!(said(&view, "you")[0]["text"], "liste yaz");
    assert_eq!(rig.acts().last().unwrap()["text"], "liste");
    rig.speak(&[5, 6], None);
    let view = rig.idle().await;
    assert!(rig.lines()[1].instructions.contains("User: liste yaz"));
    // An answer that was heard is marked, so it is not read out again.
    let answer = said(&view, "said").pop().unwrap();
    assert_eq!(
        (&answer["text"], &answer["spoken"]),
        (&json!("Tamam."), &json!(true))
    );
}

#[tokio::test]
async fn a_live_model_sees_what_the_user_points_at_while_they_speak() {
    let rig = Rig::live(vec![json!("Bu bir düğme.")], None);
    rig.hands.look.lock().unwrap()["cursor"] = json!({"x": 100, "y": 100});
    rig.hands.look.lock().unwrap()["unchanged"] = json!(true);
    rig.session.voice_begins();
    rig.session.voice_goes_on(&[0, 0]);
    tokio::time::sleep(Duration::from_millis(60)).await;
    let line = rig.lines()[0].clone();
    assert!(line.watched.lock().unwrap().is_empty(), "nothing changed");
    rig.hands.look.lock().unwrap()["cursor"] = json!({"x": 400, "y": 120});
    for _ in 0..200 {
        if !line.watched.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let seen = line.watched.lock().unwrap()[0].clone();
    assert!(
        seen.0.contains("Pointer now at (400,120)") && seen.1,
        "{seen:?}"
    );
    assert!(rig.session.voice_ends(None, Instant::now()));
    rig.idle().await;
    let shown = line.watched.lock().unwrap().len();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(line.watched.lock().unwrap().len(), shown, "and only while");
}

#[tokio::test]
async fn words_the_app_knows_need_no_live_model() {
    let rig = Rig::live(vec![], None);
    assert!(rig.speak(&[0, 0], Some("Ayarlar düğmesine tıkla")));
    rig.idle().await;
    assert_eq!(rig.acts(), [json!({"do":"click","element":2})]);
    assert!(rig.requests().is_empty());
    // Speech that was none leaves nothing behind.
    rig.session.voice_begins();
    rig.session.voice_goes_on(&[0, 0]);
    rig.session.voice_drops();
    assert!(!rig.session.voice_ends(None, Instant::now()));
    assert_eq!(rig.session.view()["phase"], "idle");
}

#[tokio::test]
async fn what_cannot_be_undone_is_asked_of_a_live_model_too() {
    let delete = json!({"steps":[{"do":"click","element":1}],"finish":"Silindi."});
    let rig = Rig::live(vec![delete], None);
    rig.speak(&[0, 0], None);
    let question = rig.asked().await["question"].clone();
    assert_eq!(question["clickOnly"], true);
    assert!(rig.acts().is_empty());
    // A sound nobody can read is no yes.
    assert!(rig.speak(&[0, 0], None));
    let view = rig.session.view();
    assert!(notes(&view).contains(&"needs_click".to_owned()));
    assert!(rig.acts().is_empty() && view["question"].is_object());
    rig.session.answer(question["id"].as_u64(), true);
    rig.idle().await;
    assert_eq!(rig.acts().len(), 1);
}

#[tokio::test]
async fn speech_while_it_works_steers_the_live_model() {
    let rig = Rig::live(vec![json!("Bitti.")], None);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.speak(&[1, 1], None);
    rig.until("a request", |_| rig.requests().len() == 1).await;
    rig.speak(&[2, 2], None);
    rig.until("the second request", |_| rig.requests().len() == 2)
        .await;
    rig.app.mind.slow.store(false, Ordering::Relaxed);
    rig.idle().await;
    let voices: Vec<Value> = rig.requests()[1]
        .iter()
        .filter(|m| m["voice"].is_string())
        .map(|m| m["voice"].clone())
        .collect();
    assert_eq!(voices, [json!("AQE="), json!("AgI=")]);
    assert_eq!(rig.lines().len(), 1, "on the line that is open");
}

#[tokio::test]
async fn the_other_model_goes_on_when_the_live_one_fails_and_the_words_are_known() {
    let rig = Rig::live(vec![json!("BROKEN"), json!("Hallettim.")], None);
    rig.speak(&[1, 1], Some("bana bir şeyler hazırla"));
    let view = rig.idle().await;
    assert_eq!(view["answer"], "Hallettim.");
    assert!(notes(&view).contains(&"live_failed".to_owned()));
    let asked = rig.requests()[1].clone();
    assert!(asked.iter().all(|m| m["voice"].is_null()));
    assert!(asked
        .last()
        .unwrap()
        .to_string()
        .contains("bana bir şeyler hazırla"));
    // With no words there is nothing to read to it.
    let rig = Rig::live(vec![json!("BROKEN")], None);
    rig.speak(&[1, 1], None);
    let view = rig.idle().await;
    assert_eq!(rig.requests().len(), 1);
    assert!(view["log"].to_string().contains("the line broke"));
}

#[tokio::test]
async fn stop_ends_the_live_voice_as_well() {
    let rig = Rig::live(vec![json!("Uzun bir cevap.")], None);
    rig.app.mind.slow.store(true, Ordering::Relaxed);
    rig.speak(&[1, 1], None);
    rig.until("a request", |_| rig.requests().len() == 1).await;
    rig.session.stop();
    let view = rig.idle().await;
    assert!(rig.app.hushed.load(Ordering::Relaxed));
    assert!(said(&view, "said").is_empty());
}

#[tokio::test]
async fn a_live_model_costs_what_it_costs() {
    let rig = Rig::live(vec![json!("Bir."), json!("İki.")], None);
    let limit = json!({ "tokenLimit": 1_000 });
    rig.store.patch(limit.as_object().unwrap()).unwrap();
    rig.speak(&[1, 1], None);
    assert_eq!(rig.idle().await["tokens"], 1_000);
    rig.speak(&[1, 1], None);
    let view = rig.idle().await;
    assert_eq!(rig.requests().len(), 1);
    assert!(view["log"].to_string().contains("token_limit"));
}

/// What decides between two readings of the same sound: "Outlook'u aç" is a command for something
/// that is here, "Autluk'u aç" is not, and words to type may be misheard.
#[tokio::test]
async fn a_reading_is_worth_what_can_be_done_with_it() {
    let rig = rig(vec![]);
    let fit = |words: &'static str| rig.session.fit(words);
    assert!(rig.session.commands());
    assert_eq!(fit("Outlook'u aç").await, Fit::Command);
    assert_eq!(fit("Autluk'u aç").await, Fit::Stranger);
    assert_eq!(fit("Aşağı kaydır").await, Fit::Command);
    assert_eq!(fit("Merhaba dünya yaz").await, Fit::Open);
    assert_eq!(fit("Bugün hava çok güzel").await, Fit::Text);
    // A command that holds text may name a program that is not here just as well.
    assert_eq!(fit("Outlook'u aç ve merhaba yaz").await, Fit::Open);
    assert_eq!(fit("Autluk'u aç ve merhaba yaz").await, Fit::Stranger);
    // So what was heard is spelled right first.
    let spell = |words: &str| rig.session.spell(words.to_owned());
    assert_eq!(spell("Autluk'u aç ve meyl yaz"), "Outlook'u aç ve mail yaz");
    // A page has an address, whatever is installed; asking changed nothing on the screen.
    assert_eq!(fit("YouTube'u aç").await, Fit::Command);

    // Once the programs are known, the ears are told of them, and words that name one are worth more.
    assert_eq!(fit("Outlook neden yavaş").await, Fit::Text);
    rig.session.learn_programs().await;
    assert_eq!(
        rig.session.names(),
        ["YouTube", "Gmail", "Google", "Outlook", "Bitbucket"]
    );
    assert_eq!(fit("Outlook neden yavaş").await, Fit::Named);
    assert_eq!(fit("Autluk neden yavaş").await, Fit::Text);
    assert!(rig.acts().is_empty());

    rig.say("Dikte et");
    rig.until("dictating", |_| rig.session.dictating()).await;
    assert!(!rig.session.commands());
    assert_eq!(fit("Aşağı kaydır").await, Fit::Text);
    // What is dictated is written as it was heard.
    let heard = "Autluk nedir".to_owned();
    assert_eq!(rig.session.spell(heard.clone()), heard);
}

#[tokio::test]
async fn words_without_the_wake_word_are_nobodys() {
    let rig = rig(vec![]);
    let wake = json!({ "wakeWord": "Jarvis" });
    rig.store.patch(wake.as_object().unwrap()).unwrap();
    assert_eq!(rig.session.fit("Aşağı kaydır").await, Fit::Stranger);
    assert_eq!(rig.session.fit("Jarvis aşağı kaydır").await, Fit::Command);
}

#[tokio::test]
async fn a_page_that_got_a_name_is_gone_to_by_it() {
    let rig = rig(vec![]);
    rig.hands.look.lock().unwrap()["page"] = json!("http://ci.example.com/job/Main");
    rig.say("buraya Jenkins de");
    assert!(notes(&rig.idle().await).contains(&"site_named".to_owned()));
    rig.say("Jenkins'e git");
    rig.idle().await;
    let gone = rig.acts().pop().unwrap();
    assert_eq!(gone["do"], "open_url");
    assert_eq!(gone["url"], "http://ci.example.com/job/Main");
    // The name goes to another page, and is no second entry.
    rig.hands.look.lock().unwrap()["page"] = json!("https://new.example.com/");
    rig.say("bu sayfaya jenkins de");
    rig.idle().await;
    let kept = rig.store.config().memories;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].text, "jenkins: https://new.example.com/");
    rig.say("Jenkins'i unut");
    rig.idle().await;
    assert!(rig.store.config().memories.is_empty());
    // A window without a page has no address to keep.
    rig.hands.look.lock().unwrap()["page"] = Value::Null;
    rig.say("buraya Jenkins de");
    assert!(notes(&rig.idle().await).contains(&"no_page".to_owned()));
    assert!(rig.store.config().memories.is_empty());
}

#[tokio::test]
async fn the_model_names_a_new_site_and_gives_no_name_away() {
    let remember = |text: &str| json!({ "tool": "remember", "arguments": { "text": text } });
    let rig = rig(vec![
        remember("Nexus: https://nexus.example.com"),
        json!("Tamam."),
        remember("Bitbucket: https://git.example.net"),
        json!("Tamam."),
    ]);
    for _ in 0..2 {
        rig.say("bana bir şeyler hazırla");
        rig.idle().await;
    }
    assert_eq!(rig.requests().len(), 4);
    let sites = rig.store.config().named_sites();
    assert_eq!(
        sites,
        [("Nexus".into(), "https://nexus.example.com".into())]
    );
}

#[tokio::test]
async fn a_server_the_app_knows_is_gone_to_unless_the_user_gave_its_name_away() {
    let rig = rig(vec![json!("Tamam.")]);
    for (text, url) in [
        ("Bitbucket'a git", "https://git.example.com"),
        (
            "Bitbucket'ın adresi https://mine.example.com",
            "https://mine.example.com",
        ),
    ] {
        rig.say(text);
        rig.idle().await;
        rig.say("Bitbucket'ı aç");
        rig.idle().await;
        assert_eq!(rig.acts().pop().unwrap()["url"], url);
    }
    rig.store.forget("Bitbucket").unwrap();
    rig.say("bana bir şeyler hazırla");
    rig.idle().await;
    let asked = Value::from(rig.requests().remove(0)).to_string();
    assert!(asked.contains("Bitbucket: https://git.example.com"));
}
