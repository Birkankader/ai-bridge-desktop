//! `ask_user`: structured questions the model puts to the user inside a turn.
//!
//! The wait is the permission card's wait: one pending request, journaled as `permission_requested`,
//! ended by the answer, by a decline or by cancelling the turn, and shown again after a reload while
//! the run is alive. A goal run may have nobody there to answer, so it never waits on an empty room:
//! with no window attached the call fails at once and tells the model to decide by itself.
use super::{
    cancelled, goal, hooks, lock, provider, store, Decision, NativeRuntime, Pending, Run,
    MAX_DECLINE_REASON,
};
use serde_json::{json, Map, Value};
use std::sync::{atomic::Ordering, Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

const NAME: &str = "ask_user";
const MAX_QUESTIONS: usize = 4;
const MIN_OPTIONS: usize = 2;
const MAX_OPTIONS: usize = 4;
const MAX_QUESTION_TEXT: usize = 1000;
const MAX_LABEL_TEXT: usize = 200;
/// The label the card adds itself: free text is always there to pick.
const OWN_ANSWER_LABEL: &str = "Other";
/// A window that reloads comes back. Only a window that stays gone this long ends a goal's question.
const DETACHED_GRACE: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    crate::sessions::live::SESSION_CLEANUP_GRACE
};
const DETACHED_POLL: Duration = if cfg!(test) {
    Duration::from_millis(10)
} else {
    Duration::from_secs(1)
};
const UNATTENDED: &str = "Nobody is present to answer: this turn is working on a goal with no window open. Do not ask again. Decide by yourself, say which assumption you made, and carry on.";
/// How much of what a declined call wanted the audit line keeps.
const MAX_DECLINE_TARGET: usize = 200;

/// What the journal says when nobody was there to answer a card. The window lists these for the user's
/// return (`UnattendedDeclines`), and a headless run prints them. Built from what the card showed.
pub(super) fn unattended_decline(requested: &Value) -> Value {
    let preview = &requested["preview"];
    let target = [
        "command",
        "path",
        "url",
        "query",
        "originalToolName",
        "name",
        "title",
    ]
    .iter()
    .find_map(|key| preview[*key].as_str())
    .or_else(|| preview["questions"][0]["question"].as_str())
    .unwrap_or_default();
    json!({
        "type":"unattended_decline",
        "toolCallId":requested["toolCallId"],
        "name":requested["name"],
        "target":target.chars().take(MAX_DECLINE_TARGET).collect::<String>(),
    })
}

fn text<'a>(value: &'a Value, key: &str, limit: usize) -> Result<&'a str, String> {
    let found = value[key]
        .as_str()
        .map(str::trim)
        .filter(|found| !found.is_empty())
        .ok_or_else(|| format!("{key} must be a non-empty string"))?;
    if found.chars().count() > limit {
        return Err(format!("{key} must be at most {limit} characters"));
    }
    Ok(found)
}

/// The questions in the one shape the card reads. A wrong call never reaches the user.
pub(super) fn parse(args: &Value) -> Result<Vec<Value>, String> {
    // A cheaper model sends an array as a JSON string; the other tools repair the same mistake.
    let parsed;
    let questions = match &args["questions"] {
        Value::String(raw) => {
            parsed = serde_json::from_str::<Value>(raw).unwrap_or(Value::Null);
            &parsed
        }
        other => other,
    };
    let questions = questions
        .as_array()
        .filter(|questions| (1..=MAX_QUESTIONS).contains(&questions.len()))
        .ok_or_else(|| format!("questions must list 1 to {MAX_QUESTIONS} questions"))?;
    let mut seen = Vec::new();
    questions
        .iter()
        .map(|item| {
            let question = text(item, "question", MAX_QUESTION_TEXT)?;
            if seen.contains(&question) {
                return Err(format!("The question \"{question}\" appears twice."));
            }
            seen.push(question);
            let options = item["options"]
                .as_array()
                .filter(|options| (MIN_OPTIONS..=MAX_OPTIONS).contains(&options.len()))
                .ok_or_else(|| {
                    format!("Each question needs {MIN_OPTIONS} to {MAX_OPTIONS} options.")
                })?;
            let mut labels = Vec::new();
            let options = options
                .iter()
                .map(|option| {
                    let label = text(option, "label", MAX_LABEL_TEXT)?;
                    if label.eq_ignore_ascii_case(OWN_ANSWER_LABEL) {
                        return Err(
                            "Leave out an \"Other\" option: the user can always type their own answer."
                                .to_owned(),
                        );
                    }
                    if labels.contains(&label) {
                        return Err(format!("The option \"{label}\" appears twice."));
                    }
                    labels.push(label);
                    Ok(json!({
                        "label": label,
                        "description": option["description"].as_str().unwrap_or(""),
                    }))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(json!({
                "question": question,
                "header": item["header"].as_str().unwrap_or(""),
                "options": options,
                "multiSelect": item["multiSelect"] == true,
            }))
        })
        .collect()
}

impl NativeRuntime {
    /// One `ask_user` call, from the card to the tool result.
    pub(super) async fn ask_user_call(
        self: &Arc<Self>,
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        hook_context: &hooks::apply::HookContext<'_>,
        id: &str,
        args: &Value,
    ) -> Result<(), String> {
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let not_started = |error: &str| {
            emit(
                json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":{"error":error},"isError":true,"outcome":"not_started"}),
            )
        };
        let questions = match parse(args) {
            Ok(questions) => questions,
            Err(error) => return not_started(&error),
        };
        // Not offered to a child, whose answers come from a parent task control with no question
        // card. This holds if a model calls it anyway.
        if run.child.is_some() {
            return not_started(
                "A delegated task cannot ask the user. Report what is needed to the main chat.",
            );
        }
        let verdict = self.hook_pre_tool(hook_context, NAME, args, id).await;
        cancelled(run)?;
        if let Some(reason) = hooks::apply::refusal(verdict, false) {
            return not_started(&reason);
        }
        emit(json!({"type":"tool_call","toolCallId":id,"name":NAME,"arguments":args}))?;
        let session = lock(journal).session_id.clone();
        let goal_run = goal::current(&lock(journal).records).is_some_and(|goal| goal.working());
        let content = if goal_run && self.sessions.subscribers(&session).is_empty() {
            emit(unattended_decline(&json!({
                "toolCallId":id,
                "name":NAME,
                "preview":{"questions":questions},
            })))?;
            json!({"error":UNATTENDED})
        } else {
            self.wait_for_answer(run, journal, &session, goal_run, id, args, questions)
                .await?
        };
        let is_error = content.get("error").is_some();
        let mut event = json!({"type":"tool_result","toolCallId":id,"name":NAME,"content":content,"isError":is_error});
        if is_error {
            event["outcome"] = json!("not_started");
        }
        emit(event)?;
        self.hook_post_tool(hook_context, NAME, args, id, &content)
            .await;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn wait_for_answer(
        &self,
        run: &Arc<Run>,
        journal: &Arc<Mutex<store::Journal>>,
        session: &str,
        goal_run: bool,
        id: &str,
        args: &Value,
        questions: Vec<Value>,
    ) -> Result<Value, String> {
        let emit = |event: Value| self.emit(journal, &run.id, event, None);
        let request = uuid::Uuid::new_v4().to_string();
        let (sender, receiver) = oneshot::channel::<Decision>();
        lock(&self.questions).insert(
            request.clone(),
            questions
                .iter()
                .filter_map(|question| question["question"].as_str().map(str::to_owned))
                .collect(),
        );
        *lock(&run.pending) = Some(Pending {
            request: request.clone(),
            call: id.into(),
            sender,
            command: None,
            secret: false,
            saved: None,
        });
        let shown = emit(
            json!({"type":"permission_requested","requestId":request,"toolCallId":id,"name":NAME,"arguments":args,"preview":{"tool":NAME,"questions":questions}}),
        );
        let decided = match shown {
            Ok(()) => Some(tokio::select! {
                _ = provider::cancelled(&run.cancel) => None,
                decision = receiver => decision.ok(),
                _ = self.window_gone(session, goal_run) => {
                    lock(&run.pending).take();
                    lock(&self.questions).remove(&request);
                    emit(unattended_decline(&json!({
                        "toolCallId":id,
                        "name":NAME,
                        "preview":{"questions":questions},
                    })))?;
                    emit(json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":false,"network":false,"cancelled":false}))?;
                    return Ok(json!({"error":UNATTENDED}));
                }
            }),
            Err(_) => None,
        };
        lock(&run.pending).take();
        lock(&self.questions).remove(&request);
        shown?;
        let decision = decided.flatten();
        let answers = decision.as_ref().and_then(|answer| answer.answers.clone());
        emit(
            json!({"type":"permission_resolved","requestId":request,"toolCallId":id,"approved":answers.is_some(),"network":false,"cancelled":run.cancel.load(Ordering::SeqCst)}),
        )?;
        Ok(match (answers, decision) {
            (Some(answers), _) => json!({"answers":answers}),
            (
                None,
                Some(Decision {
                    reason: Some(reason),
                    ..
                }),
            ) => {
                json!({"error":format!("The user declined to answer and said: {reason}")})
            }
            (None, Some(_)) => json!({"error":"The user declined to answer."}),
            (None, None) => json!({"error":"The turn was cancelled before the user answered."}),
        })
    }

    /// Ends when a goal's question has had no window for the whole grace. Any other question waits
    /// like a permission card does. `offer_new_chat` waits the same way.
    pub(super) async fn window_gone(&self, session: &str, goal_run: bool) {
        if !goal_run {
            return std::future::pending().await;
        }
        let mut gone_for = Duration::ZERO;
        while gone_for < DETACHED_GRACE {
            tokio::time::sleep(DETACHED_POLL).await;
            gone_for = if self.sessions.subscribers(session).is_empty() {
                gone_for + DETACHED_POLL
            } else {
                Duration::ZERO
            };
        }
    }

    /// The card's answers to one pending question: one non-empty text per question, none extra. A
    /// wrong set is refused and the question stays open.
    pub(crate) fn answer_question(
        &self,
        id: &str,
        run: &str,
        request: &str,
        call: &str,
        answers: &Map<String, Value>,
    ) -> Result<(), String> {
        let runs = lock(&self.runs);
        let current = runs
            .get(id)
            .ok_or("This native turn is no longer running.")?;
        if current.id != run || current.cancel.load(Ordering::SeqCst) {
            return Err("This question is no longer open.".into());
        }
        let mut pending = lock(&current.pending);
        if !pending
            .as_ref()
            .is_some_and(|open| open.request == request && open.call == call)
        {
            return Err("This question is no longer open.".into());
        }
        {
            let questions = lock(&self.questions);
            let expected = questions
                .get(request)
                .ok_or("This request is not a question.")?;
            let complete = answers.len() == expected.len()
                && expected.iter().all(|question| {
                    answers
                        .get(question)
                        .and_then(Value::as_str)
                        .is_some_and(|answer| {
                            !answer.trim().is_empty()
                                && answer.chars().count() <= MAX_DECLINE_REASON
                        })
                });
            if !complete {
                return Err("Every question needs one answer.".into());
            }
        }
        pending
            .take()
            .unwrap()
            .sender
            .send(Decision {
                approved: true,
                answers: Some(Value::Object(answers.clone())),
                ..Decision::default()
            })
            .map_err(|_| "This question is no longer open.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(text: &str, labels: &[&str]) -> Value {
        json!({"question":text,"options":labels.iter().map(|label|json!({"label":label})).collect::<Vec<_>>()})
    }

    #[test]
    fn a_call_is_read_into_the_shape_the_card_draws() {
        let parsed = parse(&json!({"questions":[{"question":" Which? ","header":"Pick","multiSelect":true,"options":[{"label":"A","description":"first"},{"label":"B"}]}]})).unwrap();
        assert_eq!(parsed[0]["question"], "Which?");
        assert_eq!(parsed[0]["header"], "Pick");
        assert_eq!(parsed[0]["multiSelect"], true);
        assert_eq!(parsed[0]["options"][0]["description"], "first");
        assert_eq!(parsed[0]["options"][1]["description"], "");
        // The array as a JSON string is the same call.
        let text = json!({"questions":[question("Which?", &["A", "B"])]}).to_string();
        let wrapped = json!({"questions":serde_json::from_str::<Value>(&text).unwrap()["questions"].to_string()});
        assert_eq!(parse(&wrapped).unwrap().len(), 1);
    }

    #[test]
    fn a_wrong_call_says_what_is_wrong() {
        let cases = [
            (json!({"questions":[]}), "1 to 4"),
            (json!({}), "1 to 4"),
            (
                json!({"questions":[question("a",&["x","y"]),question("b",&["x","y"]),question("c",&["x","y"]),question("d",&["x","y"]),question("e",&["x","y"])]}),
                "1 to 4",
            ),
            (json!({"questions":[question("a",&["x"])]}), "2 to 4"),
            (
                json!({"questions":[question("a",&["1","2","3","4","5"])]}),
                "2 to 4",
            ),
            (
                json!({"questions":[question("a",&["x","x"])]}),
                "appears twice",
            ),
            (
                json!({"questions":[question("a",&["x","y"]),question("a",&["x","y"])]}),
                "appears twice",
            ),
            (
                json!({"questions":[question("a",&["x","other"])]}),
                "own answer",
            ),
            (
                json!({"questions":[question("",&["x","y"])]}),
                "question must",
            ),
        ];
        for (args, wanted) in cases {
            let error = parse(&args).unwrap_err();
            assert!(error.contains(wanted), "{args}: {error}");
        }
    }
}
