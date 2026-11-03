//! `offer_new_chat`: the model asks whether the user's latest message belongs in a new chat.
//!
//! A message that builds on nothing this chat did, found or decided is better started fresh, and
//! only the user can say so. The model decides when to ask, so the rule is in the tool's text (the
//! user can replace the system prompt, not the tool texts), and the runtime refuses what the rule
//! forbids: a chat's first request, a turn the user did not send, a call after other tools or beside
//! them. A model that never asks costs nothing; one that asks wrongly costs the user one click.
//!
//! The card waits like `ask_user`'s. Continue here is a decline, and the model carries on. New chat
//! ends this turn without another request, and the answer hands the window the message exactly as
//! it was sent (its text, its attachments and this chat's own model choice). The window sends it as
//! the first message of a new chat in the same place, through the same send as anything typed.
//!
//! `offerNewChat: false` in the global settings file takes the tool out of the request.
use super::{
    cancelled, goal, hooks, lock, provider, question, store, Decision, NativeRuntime, Pending, Run,
    Turn,
};
use crate::settings::app::parse_settings_source;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{atomic::Ordering, Arc, Mutex};
use tokio::sync::oneshot;

const NAME: &str = "offer_new_chat";
/// The global setting that takes the tool out of the request. Only the global file counts.
pub(super) const SETTING: &str = "offerNewChat";
const MAX_TITLE: usize = 80;
/// How much of the user's message the card shows. All of it moves; this is only what is drawn.
const MAX_PREVIEW: usize = 2000;
const UNATTENDED: &str =
    "Nobody is present to answer: no window has this chat open. Carry on with the message here.";
const MOVED: &str = "The user moved this message to a new chat, where it is sent as they wrote it. It is not yours to do here: this turn ends now.";
const STAYED: &str = "The user chose to keep this message in this chat. Carry on with it here.";

/// Whether the tool is offered, from the text of the user's global settings file. Only an explicit
/// `false` turns it off: a missing key, a missing file or one that cannot be parsed keeps it on.
pub(super) fn enabled_in(settings_source: Option<&str>) -> bool {
    let Some(source) = settings_source else {
        return true;
    };
    match parse_settings_source(source) {
        Ok(settings) => settings.get(SETTING) != Some(&Value::Bool(false)),
        Err(_) => true,
    }
}

/// The same, read from the app's own data directory. Never from a project.
pub(super) fn enabled(data_dir: &Path) -> bool {
    let source = std::fs::read(data_dir.join("settings.js"))
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    enabled_in(source.as_deref())
}

/// One `offer_new_chat` call as the turn loop sees it.
#[derive(Clone, Copy)]
pub(super) struct Offer<'a> {
    pub turn: &'a Turn,
    pub id: &'a str,
    pub args: &'a Value,
    /// The call is the only one of its reply.
    pub alone: bool,
}

fn title(args: &Value) -> Result<String, String> {
    let title = args["title"]
        .as_str()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .ok_or("title must be a non-empty string")?;
    if title.chars().count() > MAX_TITLE {
        return Err(format!("title must be at most {MAX_TITLE} characters"));
    }
    Ok(title.to_owned())
}

/// Where an offer is asked from: the run's id, whether it is a delegated child, and whether this
/// process has nobody to answer any card.
#[derive(Clone, Copy)]
struct Asker<'a> {
    run: &'a str,
    child: bool,
    unattended: bool,
}

/// Why this call may not ask, in words the model acts on; `None` when it may.
fn refusal(asker: &Asker<'_>, records: &[Value], offer: &Offer<'_>) -> Option<&'static str> {
    let Asker {
        run,
        child,
        unattended,
    } = *asker;
    if child {
        return Some("A delegated task cannot move its request. Carry on with it.");
    }
    if offer.turn.origin.is_some() || unattended {
        return Some("This turn did not start from a message the user sent from a window, so there is nobody to ask. Carry on here.");
    }
    let earlier_work = records.iter().any(|record| {
        record["event"]["type"] == "turn_ended"
            && record["event"]["status"] == "completed"
            && record["runId"] != run
    });
    if !earlier_work {
        return Some("This is the first request of the chat, so there is nothing here for it to be unrelated to. Carry on here.");
    }
    if records
        .iter()
        .any(|record| record["runId"] == run && record["event"]["type"] == "tool_call")
    {
        return Some(
            "Other tools already ran for this message, so it is too late to move it. Carry on here.",
        );
    }
    if !offer.alone {
        return Some("offer_new_chat must be the only call of its reply. Carry on here; the other calls of this reply still run.");
    }
    None
}

impl NativeRuntime {
    /// One `offer_new_chat` call, from its checks to the tool result. True when the user moved the
    /// message to a new chat: the turn ends there.
    pub(super) async fn offer_new_chat_call(
        self: &Arc<Self>,
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        hook_context: &hooks::apply::HookContext<'_>,
        offer: Offer<'_>,
    ) -> Result<bool, String> {
        let Offer { turn, id, args, .. } = offer;
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let not_started = |error: &str| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":{"error":error},"isError":true,"outcome":"not_started"}),
            )
            .map(|()| false)
        };
        let title = match title(args) {
            Ok(title) => title,
            Err(error) => return not_started(&error),
        };
        let asker = Asker {
            run: &run.id,
            child: run.child.is_some(),
            unattended: self.unattended.get().is_some(),
        };
        let refused = refusal(&asker, &lock(journal).records, &offer);
        if let Some(reason) = refused {
            return not_started(reason);
        }
        let verdict = self.hook_pre_tool(hook_context, NAME, args, id).await;
        cancelled(run)?;
        if let Some(reason) = hooks::apply::refusal(verdict, false) {
            return not_started(&reason);
        }
        emit(json!({"type":"tool_call","toolCallId":id,"name":NAME,"arguments":args}))?;
        let session = lock(journal).session_id.clone();
        let goal_run = goal::current(&lock(journal).records).is_some_and(|goal| goal.working());
        let preview = json!({
            "tool":NAME,
            "title":title,
            "content":turn.content.chars().take(MAX_PREVIEW).collect::<String>(),
            "attachments":turn.attachments.len(),
        });
        let content = if goal_run && self.sessions.subscribers(&session).is_empty() {
            emit(question::unattended_decline(
                &json!({"toolCallId":id,"name":NAME,"preview":preview}),
            ))?;
            json!({"error":UNATTENDED})
        } else {
            self.wait_for_choice(run, journal, &session, goal_run, &offer, &preview)
                .await?
        };
        let moved = content["choice"] == "new_chat";
        let is_error = content.get("error").is_some();
        let mut event = json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":content,"isError":is_error});
        if is_error {
            event["outcome"] = json!("not_started");
        }
        emit(event)?;
        self.hook_post_tool(hook_context, NAME, args, id, &content)
            .await;
        Ok(moved)
    }

    async fn wait_for_choice(
        &self,
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        session: &str,
        goal_run: bool,
        offer: &Offer<'_>,
        preview: &Value,
    ) -> Result<Value, String> {
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let request = uuid::Uuid::new_v4().to_string();
        let (sender, receiver) = oneshot::channel::<Decision>();
        // The message as it was sent, for the window to send again; nothing of it is journaled twice.
        let mut moved = json!({"content":offer.turn.content,"attachments":offer.turn.attachments});
        if let Ok(Some(choice)) = self
            .store
            .model_choice(&offer.turn.working_dir, &offer.turn.session_id)
        {
            moved["nativeModel"] = choice;
        }
        lock(&self.offers).insert(request.clone(), moved);
        *lock(&run.pending) = Some(Pending {
            request: request.clone(),
            call: offer.id.into(),
            sender,
            command: None,
            secret: false,
        });
        let shown = emit(
            json!({"type":"permission_requested","requestId":request,"toolCallId":offer.id,"name":NAME,"arguments":offer.args,"preview":preview}),
        );
        let decided = match shown {
            Ok(()) => Some(tokio::select! {
                _ = provider::cancelled(&run.cancel) => None,
                decision = receiver => decision.ok(),
                _ = self.window_gone(session, goal_run) => {
                    lock(&run.pending).take();
                    lock(&self.offers).remove(&request);
                    emit(question::unattended_decline(&json!({
                        "toolCallId":offer.id,
                        "name":NAME,
                        "preview":preview,
                    })))?;
                    emit(json!({"type":"permission_resolved","requestId":request,"toolCallId":offer.id,"approved":false,"network":false,"cancelled":false}))?;
                    return Ok(json!({"error":UNATTENDED}));
                }
            }),
            Err(_) => None,
        };
        lock(&run.pending).take();
        lock(&self.offers).remove(&request);
        shown?;
        let decision = decided.flatten();
        let approved = decision.as_ref().is_some_and(|decision| decision.approved);
        emit(
            json!({"type":"permission_resolved","requestId":request,"toolCallId":offer.id,"approved":approved,"network":false,"cancelled":run.cancel.load(Ordering::SeqCst)}),
        )?;
        Ok(match decision {
            Some(Decision { approved: true, .. }) => json!({"choice":"new_chat","message":MOVED}),
            Some(_) => json!({"choice":"here","message":STAYED}),
            None => json!({"error":"The turn was cancelled before the user answered."}),
        })
    }

    /// The card's choice on one open offer. `move_it` hands back what the window sends as the new
    /// chat's first message; otherwise the message stays here. `None` when the request is not an
    /// offer, so the caller answers it as any other card.
    pub(crate) fn answer_offer(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        move_it: bool,
    ) -> Option<Result<Option<Value>, String>> {
        let moved = lock(&self.offers).get(request).cloned()?;
        let answered = (|| {
            let runs = lock(&self.runs);
            let current = runs
                .get(id)
                .ok_or("This native turn is no longer running.")?;
            if current.id != run || current.cancel.load(Ordering::SeqCst) {
                return Err("This offer is no longer open.".to_owned());
            }
            let mut pending = lock(&current.pending);
            if !pending
                .as_ref()
                .is_some_and(|open| open.request == request && open.call == call)
            {
                return Err("This offer is no longer open.".to_owned());
            }
            pending
                .take()
                .unwrap()
                .sender
                .send(Decision {
                    approved: move_it,
                    ..Decision::default()
                })
                .map_err(|_| "This offer is no longer open.".to_owned())?;
            Ok(move_it.then_some(moved))
        })();
        Some(answered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_false_takes_the_tool_out() {
        assert!(enabled_in(None));
        assert!(enabled_in(Some("export default {};")));
        assert!(enabled_in(Some("export default { offerNewChat: true };")));
        assert!(enabled_in(Some("not a settings file {")));
        assert!(!enabled_in(Some("export default { offerNewChat: false };")));
    }

    fn turn(origin: Option<&'static str>) -> Turn {
        Turn {
            session_id: "chat".into(),
            working_dir: "/work".into(),
            content: "Plan me a trip".into(),
            attachments: vec![],
            message_id: "m".into(),
            mode: None,
            roots: vec![],
            operation: None,
            goal: None,
            origin,
        }
    }

    fn record(run: &str, event: Value) -> Value {
        json!({"runId":run,"event":event})
    }

    #[test]
    fn only_a_users_message_after_earlier_work_and_before_any_tool_may_ask() {
        let root = Asker {
            run: "now",
            child: false,
            unattended: false,
        };
        let typed = turn(None);
        let offer = |alone| Offer {
            turn: &typed,
            id: "call",
            args: &Value::Null,
            alone,
        };
        let earlier = record("old", json!({"type":"turn_ended","status":"completed"}));
        let done = std::slice::from_ref(&earlier);
        assert_eq!(refusal(&root, done, &offer(true)), None);

        let first = refusal(&root, &[], &offer(true)).unwrap();
        assert!(first.contains("first request"), "{first}");
        // A turn that ended any other way did nothing to be unrelated to.
        let stopped = record("old", json!({"type":"turn_ended","status":"cancelled"}));
        assert!(refusal(&root, &[stopped], &offer(true)).is_some());

        let ran = record("now", json!({"type":"tool_call","name":"read_file"}));
        let late = refusal(&root, &[earlier.clone(), ran], &offer(true)).unwrap();
        assert!(late.contains("too late"), "{late}");

        let beside = refusal(&root, done, &offer(false)).unwrap();
        assert!(beside.contains("only call"), "{beside}");

        let headless = Asker {
            unattended: true,
            ..root
        };
        let alone = refusal(&headless, done, &offer(true)).unwrap();
        assert!(alone.contains("nobody to ask"), "{alone}");
        let child = Asker {
            child: true,
            ..root
        };
        assert!(refusal(&child, done, &offer(true)).is_some());
        let goal = turn(Some("goal"));
        let from_goal = Offer {
            turn: &goal,
            id: "call",
            args: &Value::Null,
            alone: true,
        };
        assert!(refusal(&root, done, &from_goal).is_some());
    }

    #[test]
    fn a_title_is_short_text() {
        assert_eq!(
            title(&json!({"title":"  Fix the login page "})).unwrap(),
            "Fix the login page"
        );
        assert!(title(&json!({"title":"   "})).is_err());
        assert!(title(&json!({})).is_err());
        assert!(title(&json!({"title":"x".repeat(MAX_TITLE + 1)})).is_err());
    }
}
