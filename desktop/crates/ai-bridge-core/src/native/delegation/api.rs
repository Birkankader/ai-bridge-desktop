//! Scoped task inspection and controls. Observation never creates execution work.
use super::*;
use crate::native::PermissionAnswer;
/// The rail's row of a child takes its latest task's state and keeps the day the child started.
fn keep_created(row: &mut Value, mut next: Value) {
    next["createdAt"] = row["createdAt"].clone();
    *row = next;
}
impl NativeRuntime {
    /// The tombstone closes admission before asynchronous stop/join begins. The answer is whether
    /// this call wrote it, and not an earlier delete that did not finish.
    pub fn begin_native_delete(&self, cwd: &str, root: &str) -> Result<bool, String> {
        let _admission = lock(&self.admission);
        if self.store.delegation(cwd, root)?.is_some() {
            return Err("Owned tasks can only be deleted with their parent".into());
        }
        let dir = self.store.directory(cwd, root)?;
        let path = dir.join("deletion.json");
        if path.exists() {
            return Ok(false);
        }
        // A headless run writing this chat is not stopped from here, so the chat stays until it ends.
        let _writer = self.store.hold(cwd, root)?;
        let records = self.store.read(cwd, root)?;
        let mut children = vec![];
        for r in records
            .iter()
            .filter(|r| r["event"]["type"] == "delegation_task_accepted")
        {
            let e = &r["event"];
            let child = e["task"]["childSessionId"]
                .as_str()
                .ok_or("Invalid owned child identity")?;
            self.verify_native_task(
                cwd,
                root,
                r["runId"].as_str().ok_or("Invalid root run")?,
                e["task"]["taskId"].as_str().ok_or("Invalid owned task")?,
                child,
            )?;
            // A followed-up child has several tasks and one folder, owned by its first.
            if !children
                .iter()
                .any(|entry: &Value| entry["childSessionId"] == child)
            {
                children.push(json!({"childSessionId":child,"delegation":e["delegation"]}));
            }
        }
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|_| "Native deletion tombstone cannot be saved")?;
        file.write_all(
            json!({"schemaVersion":1,"rootSessionId":root,"children":children})
                .to_string()
                .as_bytes(),
        )
        .and_then(|_| file.sync_all())
        .map_err(|_| "Native deletion tombstone cannot be flushed")?;
        for group in lock(&self.groups)
            .values()
            .filter(|g| g.root_session == root && lock(&g.journal).dir == dir)
        {
            group.cancel_all();
        }
        Ok(true)
    }
    /// Takes the tombstone of a refused delete back while everything of the chat is still there:
    /// with it the chat would take no message until a later delete went through.
    pub fn withdraw_native_delete(&self, cwd: &str, root: &str) -> Result<(), String> {
        let _admission = lock(&self.admission);
        std::fs::remove_file(self.store.directory(cwd, root)?.join("deletion.json"))
            .map_err(|_| "Native deletion tombstone cannot be removed".into())
    }
    pub fn finish_native_delete(&self, cwd: &str, root: &str) -> Result<(), String> {
        let dir = self.store.directory(cwd, root)?;
        let tombstone: Value = serde_json::from_slice(
            &std::fs::read(dir.join("deletion.json"))
                .map_err(|_| "Native deletion tombstone missing")?,
        )
        .map_err(|_| "Native deletion tombstone invalid")?;
        if tombstone["rootSessionId"] != root || tombstone["schemaVersion"] != 1 {
            return Err("Native deletion identity invalid".into());
        }
        if self.active(root) {
            return Err("Native task cleanup is not finished".into());
        }
        let records = self.store.read(cwd, root)?;
        for entry in tombstone["children"]
            .as_array()
            .ok_or("Native deletion children invalid")?
        {
            let child = entry["childSessionId"]
                .as_str()
                .ok_or("Native deletion child invalid")?;
            let owned = records.iter().any(|r| {
                r["event"]["type"] == "delegation_task_accepted"
                    && r["event"]["task"]["childSessionId"] == child
                    && r["event"]["delegation"] == entry["delegation"]
            });
            if !owned || self.active(child) {
                return Err("Native deletion child ownership/cleanup invalid".into());
            }
            let child_dir = self.store.directory(cwd, child)?;
            if child_dir.exists() {
                let child_dir = self.store.validated_delete_directory(cwd, child)?;
                if self.store.delegation(cwd, child)?.as_ref() != Some(&entry["delegation"]) {
                    return Err("Native deletion child metadata changed".into());
                }
                std::fs::remove_dir_all(&child_dir)
                    .map_err(|_| "Native child deletion failed; repeat Delete to finish")?;
            }
        }
        lock(&self.groups).retain(|(directory, _), _| directory != &dir);
        self.store.delete(cwd, root)
    }
    pub fn reconcile_native_delegation(&self, cwd: &str, root: &str) -> Result<(), String> {
        if self.active(root)
            || !self.store.exists(cwd, root)
            || self
                .store
                .directory(cwd, root)?
                .join("deletion.json")
                .exists()
        {
            return Ok(());
        }
        #[cfg(test)]
        {
            let hook = lock(&self.before_reconcile_lock).take();
            if let Some(hook) = hook {
                hook();
            }
        }
        let _admission = lock(&self.admission);
        if self.active(root) {
            return Ok(());
        }
        let records = self.store.read_delegation(cwd, root)?;
        let mut repairs = vec![];
        for accepted in records
            .iter()
            .filter(|r| r["event"]["type"] == "delegation_task_accepted")
        {
            let mut task = accepted["event"]["task"].clone();
            let id = task["taskId"]
                .as_str()
                .ok_or("Invalid task identity")?
                .to_owned();
            let run = accepted["runId"].as_str().ok_or("Invalid task run")?;
            let latest = records.iter().rev().find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["taskId"] == id
            });
            if latest.is_some_and(|r| terminal(r["event"]["task"]["status"].as_str().unwrap_or("")))
            {
                continue;
            }
            if let Some(latest) = latest {
                task = latest["event"]["task"].clone();
            }
            let child = task["childSessionId"]
                .as_str()
                .ok_or("Invalid child identity")?
                .to_owned();
            let inspected = self
                .verify_native_task(cwd, root, run, &id, &child)
                .and_then(|_| self.store.read(cwd, &child));
            let child_records = inspected.as_ref().ok();
            let isolated = accepted["event"]["delegation"].get("worktree").is_some();
            let saved_changes = if isolated {
                self.native_task_worktree_intent(cwd, root, run, &id, &child)
                    .and_then(|intent| intent.ok_or("Worktree ownership missing".into()))
                    .and_then(|intent| self.worktrees.changes_page(&intent, 0))
                    .ok()
                    .and_then(|page| {
                        let changes = &page["changes"];
                        let hash = changes["manifestSha256"].as_str()?;
                        let baseline = changes["baselineSha256"].as_str()?;
                        let root_prepared = records.iter().any(|r| {
                            r["runId"] == run
                                && r["event"]["type"] == "delegation_worktree_prepared"
                                && r["event"]["taskId"] == id
                                && r["event"]["childSessionId"] == child
                                && r["event"]["receipt"]["baselineSha256"] == baseline
                        });
                        let child_prepared = child_records.is_some_and(|records| {
                            records.iter().any(|r| {
                                r["runId"] == task["childRunId"]
                                    && r["event"]["type"] == "delegation_worktree_prepared"
                                    && r["event"]["receipt"]["baselineSha256"] == baseline
                            })
                        });
                        let child_result = child_records.is_some_and(|records| {
                            records.iter().any(|r| {
                                r["runId"] == task["childRunId"]
                                    && r["event"]["type"] == "delegation_worktree_result"
                                    && r["event"]["receipt"]["manifestSha256"] == hash
                                    && r["event"]["receipt"]["baselineSha256"] == baseline
                            })
                        });
                        let root_result = records.iter().find(|r| {
                            r["runId"] == run
                                && r["event"]["type"] == "delegation_worktree_result"
                                && r["event"]["taskId"] == id
                                && r["event"]["childSessionId"] == child
                        });
                        let root_result_valid = root_result.is_none_or(|r| {
                            r["event"]["receipt"]["manifestSha256"] == hash
                                && r["event"]["receipt"]["baselineSha256"] == baseline
                        });
                        if !(root_prepared && child_prepared && child_result && root_result_valid) {
                            return None;
                        }
                        let intent = self
                            .native_task_worktree_intent(cwd, root, run, &id, &child)
                            .ok()
                            .flatten()?;
                        self.worktrees
                            .verify_saved_result(&intent, baseline, hash)
                            .ok()?;
                        Some(changes.clone())
                    })
            } else {
                None
            };
            let changes_ready = saved_changes
                .as_ref()
                .is_some_and(|changes| changes["state"] == "ready");
            let child_end = child_records.and_then(|r| {
                r.iter().rev().find(|r| {
                    r["runId"] == task["childRunId"] && r["event"]["type"] == "turn_ended"
                })
            });
            let uncertain = child_records.is_none_or(|records| {
                records.iter().any(|r| {
                    matches!(
                        r["event"]["type"].as_str(),
                        Some("mcp_uncertain" | "delegation_effect_uncertain")
                    ) || r["event"]["outcome"] == "unknown"
                        || r["event"]["type"] == "tool_intent"
                            && !records.iter().any(|outcome| {
                                outcome["event"]["type"] == "tool_result"
                                    && outcome["event"]["toolCallId"] == r["event"]["toolCallId"]
                                    && outcome["event"]["outcome"] != "unknown"
                            })
                })
            });
            let status = if uncertain {
                "uncertain"
            } else if isolated && !changes_ready {
                "interrupted"
            } else if let Some(ended) = child_end {
                ended["event"]["status"].as_str().unwrap_or("interrupted")
            } else {
                "interrupted"
            };
            let message = if uncertain {
                "An interrupted delegated task has unresolved possible effects. Inspect its original child history and checkpoint before acting. No execution was replayed."
            } else {
                "The delegated task was interrupted by app shutdown. No model or tool execution was replayed."
            };
            let text = child_records
                .and_then(|r| {
                    r.iter().rev().find(|r| {
                        r["runId"] == task["childRunId"]
                            && r["event"]["type"] == "assistant_message"
                    })
                })
                .and_then(|r| r["event"]["text"].as_str())
                .unwrap_or(message);
            let output = self
                .store
                .directory(cwd, root)?
                .join("output")
                .join(format!("delegation-{id}.txt"));
            // The child's journal is the evidence and the file only its copy: a copy a crash left half
            // written, or that differs, is written again from the journal and the task asks to be
            // inspected. Refusing here failed every later turn of the parent.
            let saved = std::fs::read(&output).ok();
            let replaced = saved
                .as_deref()
                .is_some_and(|saved| saved != text.as_bytes());
            if saved.is_none() || replaced {
                if replaced {
                    tracing::warn!(task = %id, "a saved task result differs from its journal; written again");
                }
                crate::settings::atomic_json::atomic_write_bytes(&output, text.as_bytes(), false)
                    .map_err(|_| "Could not save reconciled native result")?;
            }
            let head = child_records
                .and_then(|r| r.last())
                .map(|r| r["seq"].clone())
                .unwrap_or(json!(0));
            let mut end = text.len().min(16 * 1024);
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            task["status"] = json!(status);
            task["endedAt"] = json!(crate::time::iso_now());
            task["error"] = json!(inspected
                .as_ref()
                .err()
                .map(String::as_str)
                .unwrap_or(message));
            task["result"] = json!({"receiptId":format!("{id}-{}",head.as_u64().unwrap_or(0)),"text":&text[..end],"truncated":end<text.len(),"totalBytes":text.len(),"nextOffset":if end<text.len(){Some(end)}else{None},"outputPath":output,"sha256":super::super::mcp::digest(text.as_bytes()),"sourceHeadSeq":head,"sourceJournalSha256":std::fs::read(self.store.directory(cwd,&child)?.join("journal.jsonl")).map(|b|super::super::mcp::digest(&b)).unwrap_or_else(|_|super::super::mcp::digest(&[])),"inspectionRequired":uncertain || replaced || (isolated && !changes_ready)});
            if isolated {
                task["result"]["changes"] = saved_changes.unwrap_or_else(|| json!({"schemaVersion":1,"state":"incomplete","appliedToSource":false,"error":"Saved worktree result is incomplete after interruption"}));
                if task["workspace"]["state"] == "preparing" {
                    task["workspace"]["state"] = json!("interrupted");
                }
            }
            task.as_object_mut().unwrap().remove("pendingPermission");
            if let Some(events) = child_records {
                task["usage"] = counted_usage(
                    events,
                    task["childRunId"].as_str().unwrap(),
                    task["consumed"]["requests"].as_u64().unwrap(),
                );
            }
            if uncertain
                && !records.iter().any(|r| {
                    r["runId"] == run
                        && r["event"]["type"] == "delegation_uncertain"
                        && r["event"]["taskId"] == id
                })
            {
                repairs.push((run.to_owned(),json!({"type":"delegation_uncertain","taskId":id,"childSessionId":child,"childRunId":task["childRunId"],"sourceSeq":head,"sourceEventSha256":child_records.and_then(|r|r.last()).map(|r|super::super::mcp::hash(&r["event"])).unwrap_or_else(||super::super::mcp::hash(&json!(null))),"message":message})));
            }
            repairs.push((
                run.to_owned(),
                json!({"type":"delegation_task_updated","task":task}),
            ));
        }
        if !repairs.is_empty() {
            let journal = self.store.shared(cwd, root)?;
            for (run, event) in repairs {
                self.emit(&journal, &run, event, None)?;
            }
        }
        Ok(())
    }
    /// Brings the results a closed run left into this one. One that cannot be vouched for stays out,
    /// and why is returned, while the others still come in; it used to stop all of them.
    pub fn recover_native_results(
        &self,
        cwd: &str,
        root: &str,
        new_run: &str,
        journal: &Mutex<store::Journal>,
    ) -> Result<Vec<String>, String> {
        // Only the records this reads are taken from the journal: a copy of every record at every
        // turn made each message of a long chat slower than the one before.
        let (mut delivered, updates) = {
            let journal = lock(journal);
            let delivered = journal
                .of_kinds(&["delegation_results", "delegation_recovered_results"])
                .into_iter()
                .filter_map(|record| record["event"]["receiptIds"].as_array())
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect::<HashSet<String>>();
            // Newest first, and only what could still be brought in.
            let updates = journal
                .of_kind("delegation_task_updated")
                .rev()
                .filter(|record| {
                    let task = &record["event"]["task"];
                    task["result"]["receiptId"]
                        .as_str()
                        .is_some_and(|receipt| !delivered.contains(receipt))
                        && task["result"]["inspectionRequired"] == false
                        && terminal(task["status"].as_str().unwrap_or(""))
                })
                .cloned()
                .collect::<Vec<Value>>();
            (delivered, updates)
        };
        let mut selected_run = None;
        let mut results = vec![];
        let mut refused = vec![];
        for record in &updates {
            let task = &record["event"]["task"];
            let Some(receipt) = task["result"]["receiptId"].as_str() else {
                continue;
            };
            if delivered.contains(receipt)
                || task["result"]["inspectionRequired"] != false
                || !terminal(task["status"].as_str().unwrap_or(""))
            {
                continue;
            }
            let Some(run) = record["runId"].as_str() else {
                refused.push(format!("{receipt}: Invalid historical root run"));
                continue;
            };
            if run == new_run {
                continue;
            }
            if selected_run
                .as_deref()
                .is_some_and(|selected| selected != run)
            {
                continue;
            }
            let (Some(child), Some(task_id)) =
                (task["childSessionId"].as_str(), task["taskId"].as_str())
            else {
                refused.push(format!("{receipt}: Invalid historical task"));
                continue;
            };
            if let Err(error) = self
                .verify_native_task(cwd, root, run, task_id, child)
                .and_then(|_| self.verify_native_receipt(cwd, root, task))
            {
                refused.push(format!("{task_id}: {error}"));
                continue;
            }
            selected_run = Some(run.to_owned());
            results.push(task.clone());
            delivered.insert(receipt.into());
            if results.len() == 4 {
                break;
            }
        }
        if let Some(source) = selected_run {
            self.emit(journal,new_run,json!({"type":"delegation_recovered_results","sourceRootRunId":source,"receiptIds":results.iter().map(|t|t["result"]["receiptId"].clone()).collect::<Vec<_>>(),"results":results}),None)?;
        }
        Ok(refused)
    }
    pub fn verify_native_receipt(&self, cwd: &str, root: &str, task: &Value) -> Result<(), String> {
        let child = task["childSessionId"]
            .as_str()
            .ok_or("Native child identity invalid")?;
        let id = task["taskId"]
            .as_str()
            .ok_or("Native task identity invalid")?;
        let records = self.store.read(cwd, child)?;
        let head = task["result"]["sourceHeadSeq"]
            .as_u64()
            .ok_or("Native receipt head invalid")?;
        let all = std::fs::read(self.store.directory(cwd, child)?.join("journal.jsonl"))
            .map_err(|_| "Native receipt source unavailable")?;
        let mut prefix = vec![];
        for line in all.split_inclusive(|b| *b == b'\n') {
            let record: Value =
                serde_json::from_slice(line).map_err(|_| "Native receipt source corrupt")?;
            if record["seq"]
                .as_u64()
                .ok_or("Native receipt source sequence invalid")?
                > head
            {
                break;
            }
            prefix.extend_from_slice(line);
        }
        if head > 0 && !records.iter().any(|r| r["seq"] == head)
            || super::super::mcp::digest(&prefix)
                != task["result"]["sourceJournalSha256"].as_str().unwrap_or("")
        {
            return Err("Native result source changed; inspect the original child evidence".into());
        }
        let output = self
            .store
            .directory(cwd, root)?
            .join("output")
            .join(format!("delegation-{id}.txt"));
        let bytes = std::fs::read(output).map_err(|_| "Native saved result unavailable")?;
        if super::super::mcp::digest(&bytes) != task["result"]["sha256"].as_str().unwrap_or("")
            || bytes.len() as u64 != task["result"]["totalBytes"].as_u64().unwrap_or(u64::MAX)
        {
            return Err("Native saved result changed; inspect before acting".into());
        }
        if task["workspace"].is_object() {
            let run = task["rootRunId"]
                .as_str()
                .ok_or("Native root run identity invalid")?;
            let intent = self
                .native_task_worktree_intent(cwd, root, run, id, child)?
                .ok_or("Native worktree ownership missing")?;
            let page = self.worktrees.changes_page(&intent, 0)?;
            let expected = task["result"]["changes"]["manifestSha256"]
                .as_str()
                .ok_or("Native saved changes receipt missing")?;
            let baseline = task["result"]["changes"]["baselineSha256"]
                .as_str()
                .ok_or("Native saved baseline receipt missing")?;
            if page["changes"]["manifestSha256"] != expected
                || page["changes"]["baselineSha256"] != baseline
            {
                return Err("Native saved changes differ from terminal evidence".into());
            }
            self.worktrees
                .verify_saved_result(&intent, baseline, expected)?;
            let root_records = self.store.read(cwd, root)?;
            let root_prepared = root_records.iter().any(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_worktree_prepared"
                    && r["event"]["taskId"] == id
                    && r["event"]["receipt"]["baselineSha256"] == baseline
            });
            let child_prepared = records.iter().any(|r| {
                r["event"]["type"] == "delegation_worktree_prepared"
                    && r["event"]["receipt"]["baselineSha256"] == baseline
            });
            let child_result = records.iter().any(|r| {
                r["event"]["type"] == "delegation_worktree_result"
                    && r["event"]["receipt"]["manifestSha256"] == expected
                    && r["event"]["receipt"]["baselineSha256"] == baseline
            });
            if !root_prepared || !child_prepared || !child_result {
                return Err(
                    "Native saved changes have no matching prepared/result evidence".into(),
                );
            }
        }
        Ok(())
    }
    pub fn mirror_native_child_notice(
        &self,
        cwd: &str,
        child: &str,
        record: &Value,
    ) -> Result<(), String> {
        let Some(metadata) = self.store.latest_delegation(cwd, child)? else {
            return Ok(());
        };
        let root = metadata["rootSessionId"]
            .as_str()
            .ok_or("Native notice parent invalid")?;
        let run = metadata["rootRunId"]
            .as_str()
            .ok_or("Native notice root run invalid")?;
        let task = metadata["taskId"]
            .as_str()
            .ok_or("Native notice task invalid")?;
        let _admission = lock(&self.admission);
        self.verify_native_task(cwd, root, run, task, child)?;
        let journal = self.store.shared(cwd, root)?;
        let child_run = lock(&journal)
            .records
            .iter()
            .find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_task_accepted"
                    && r["event"]["task"]["taskId"] == task
            })
            .and_then(|r| r["event"]["task"]["childRunId"].as_str().map(str::to_owned))
            .ok_or("Native notice child run missing")?;
        if lock(&journal)
            .of_kind("delegation_child_notice")
            .any(|r| r["event"]["taskId"] == task && r["event"]["sourceSeq"] == record["seq"])
        {
            return Ok(());
        }
        self.emit(&journal,run,json!({"type":"delegation_child_notice","taskId":task,"childSessionId":child,"childRunId":child_run,"sourceSeq":record["seq"],"sourceEventSha256":super::super::mcp::hash(&record["event"]),"message":record["event"]["message"]}),None)
    }
    fn live_group(
        &self,
        cwd: &str,
        session: &str,
        run: &str,
    ) -> Result<Option<Arc<Group>>, String> {
        let dir = self.store.directory(cwd, session)?;
        Ok(lock(&self.groups).get(&(dir, run.into())).cloned())
    }
    /// `GET_CHILD_SESSIONS`: every child this root chat started, across all its runs, oldest first.
    /// The root journal is the task database; a status it still calls running after a restart is
    /// corrected by the next turn's reconciliation, and the rail takes "running" from the queue.
    pub fn child_sessions(&self, cwd: &str, root: &str) -> Result<Vec<Value>, String> {
        if self.store.delegation(cwd, root)?.is_some() {
            return Ok(Vec::new());
        }
        let row = |task: &Value, updated: &Value| {
            json!({
                "id": task["childSessionId"],
                "kind": "native",
                "parentSessionId": root,
                "title": task["title"],
                "status": task["status"],
                "createdAt": task["createdAt"],
                "updatedAt": updated,
                "taskId": task["taskId"],
                "rootRunId": task["rootRunId"],
                "childRunId": task["childRunId"],
                "readOnly": task["readOnly"],
                // The user's agent that runs it, so the rail can draw that agent's mark; null for
                // the general agent.
                "agent": task["agent"],
            })
        };
        let mut rows: Vec<Value> = Vec::new();
        for record in self.store.read_delegation(cwd, root)? {
            let event = &record["event"];
            match event["type"].as_str() {
                Some("delegation_task_accepted") => {
                    let next = row(&event["task"], &record["timestamp"]);
                    // A follow-up is a new task of the same child: one row, its latest task.
                    match rows.iter().position(|r| r["id"] == next["id"]) {
                        Some(at) => keep_created(&mut rows[at], next),
                        None => rows.push(next),
                    }
                }
                Some("delegation_task_updated") => {
                    let next = row(&event["task"], &record["timestamp"]);
                    if let Some(at) = rows.iter().position(|r| r["id"] == next["id"]) {
                        keep_created(&mut rows[at], next);
                    }
                }
                _ => {}
            }
        }
        Ok(rows)
    }
    /// `follow_up_task`: the accepted event and final state of the most recent task of the child
    /// that `task_id` belongs to, so a follow-up to an older task of the chain still goes on from
    /// the end of the conversation.
    pub(crate) fn latest_child_task(
        &self,
        cwd: &str,
        root: &str,
        task_id: &str,
    ) -> Result<(Value, Value), String> {
        let records = self.store.read_delegation(cwd, root)?;
        let accepted = |r: &&Value| r["event"]["type"] == "delegation_task_accepted";
        let child = records
            .iter()
            .filter(accepted)
            .find(|r| r["event"]["task"]["taskId"] == task_id)
            .map(|r| r["event"]["task"]["childSessionId"].clone())
            .ok_or("This task does not belong to this conversation")?;
        let last = records
            .iter()
            .rev()
            .filter(accepted)
            .find(|r| r["event"]["task"]["childSessionId"] == child)
            .ok_or("This task does not belong to this conversation")?;
        let id = &last["event"]["task"]["taskId"];
        let task = records
            .iter()
            .rev()
            .find(|r| {
                r["runId"] == last["runId"]
                    && r["event"]["type"] == "delegation_task_updated"
                    && r["event"]["task"]["taskId"] == *id
            })
            .map_or(&last["event"]["task"], |r| &r["event"]["task"]);
        if !terminal(task["status"].as_str().unwrap_or("")) {
            return Err("This child has not finished. Call wait_for_tasks first.".into());
        }
        if task["status"] == "uncertain" || task["result"]["inspectionRequired"] == true {
            return Err(
                "This child's outcome needs inspection by the user, so it cannot go on.".into(),
            );
        }
        Ok((last["event"].clone(), task.clone()))
    }
    /// `GET_SESSION_PARENT`: the root chat and task of a native child, or nothing for a root chat.
    pub fn session_parent(&self, cwd: &str, id: &str) -> Result<Option<Value>, String> {
        if !self.store.exists(cwd, id) {
            return Ok(None);
        }
        let Some(delegation) = self.store.delegation(cwd, id)? else {
            return Ok(None);
        };
        let root = delegation["rootSessionId"]
            .as_str()
            .ok_or("Native child ownership metadata is invalid")?;
        let row = self
            .child_sessions(cwd, root)?
            .into_iter()
            .find(|row| row["id"] == id)
            .ok_or("Native child has no reciprocal accepted root record")?;
        Ok(Some(json!({
            "rootSessionId": root,
            "rootRunId": row["rootRunId"],
            "taskId": row["taskId"],
            "childSessionId": id,
            "childRunId": row["childRunId"],
            "title": row["title"],
            "status": row["status"],
            "readOnly": row["readOnly"],
        })))
    }
    /// `GET_NATIVE_TASKS`: the run's task group, and the chat's last merge of task results.
    pub fn native_tasks(
        &self,
        cwd: &str,
        session: &str,
        requested: Option<&str>,
    ) -> Result<Value, String> {
        let mut value = self.native_task_group(cwd, session, requested)?;
        value["merge"] = crate::native::merge::board(self, cwd, session);
        Ok(value)
    }
    fn native_task_group(
        &self,
        cwd: &str,
        session: &str,
        requested: Option<&str>,
    ) -> Result<Value, String> {
        if self.store.delegation(cwd, session)?.is_some() {
            return Err("Owned task inspection requires its parent identity".into());
        }
        self.reconcile_native_delegation(cwd, session)?;
        let records = self.store.read_delegation(cwd, session)?;
        let run = requested.map(str::to_owned).or_else(|| {
            records
                .iter()
                .rev()
                .find(|r| r["event"]["type"] == "delegation_started")
                .and_then(|r| r["runId"].as_str().map(str::to_owned))
        });
        let Some(run) = run else {
            return Ok(json!({"group":null}));
        };
        if let Some(group) = self.live_group(cwd, session, &run)? {
            return Ok(json!({"group":group.snapshot()}));
        }
        let mut group = Value::Null;
        for record in records.iter().filter(|r| r["runId"] == run) {
            let e = &record["event"];
            match e["type"].as_str() {
                Some("delegation_started" | "delegation_finished" | "delegation_group_updated") => {
                    group = e["group"].clone()
                }
                Some("delegation_task_updated") => {
                    if let Some(tasks) = group["tasks"].as_array_mut() {
                        if let Some(i) = tasks
                            .iter()
                            .position(|t| t["taskId"] == e["task"]["taskId"])
                        {
                            tasks[i] = e["task"].clone();
                        } else {
                            tasks.push(e["task"].clone());
                        }
                    }
                }
                _ => {}
            }
            if e["type"]
                .as_str()
                .is_some_and(|t| t.starts_with("delegation_"))
            {
                group["revision"] = record["seq"].clone();
            }
        }
        if !group.is_null() {
            let unfinished = group["status"] != "completed"
                && group["status"] != "failed"
                && group["status"] != "cancelled";
            if unfinished {
                group["status"] = json!("interrupted");
            }
            if let Some(tasks) = group["tasks"].as_array_mut() {
                for task in tasks {
                    task.as_object_mut().unwrap().remove("pendingPermission");
                    if !terminal(task["status"].as_str().unwrap_or("")) {
                        task["status"] = json!("interrupted");
                        task["error"]=json!("The app stopped before this task's terminal receipt. No model/tool work was replayed. Inspect its saved history and checkpoint.");
                        // Verify persisted links even for interrupted tasks; corrupt siblings stay visible.
                        if let Err(error) = self.verify_native_task(
                            cwd,
                            session,
                            &run,
                            task["taskId"].as_str().unwrap(),
                            task["childSessionId"].as_str().unwrap(),
                        ) {
                            task["error"] = json!(error);
                        }
                    }
                }
            }
        }
        if !group.is_null() {
            let parent = usage(&self.store.read_task_run(cwd, session, &run)?, &run);
            count_usage(&mut group, parent);
            // The group's own copy may be older than its tasks' records.
            count_consumed(&mut group);
        }
        Ok(json!({"group":group}))
    }
    pub fn verify_native_task(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child: &str,
    ) -> Result<Vec<PathBuf>, String> {
        let records = self.store.read(cwd, root)?;
        let launch = records
            .iter()
            .find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_task_accepted"
                    && r["event"]["task"]["taskId"] == task
                    && r["event"]["task"]["childSessionId"] == child
            })
            .ok_or("Native child has no reciprocal accepted root record")?;
        let metadata = self
            .store
            .task_delegation(cwd, child, task)?
            .ok_or("Native child ownership metadata is missing")?;
        if metadata != launch["event"]["delegation"]
            || metadata["rootSessionId"] != root
            || metadata["rootRunId"] != run
            || metadata["taskId"] != task
            || metadata["depth"] != 1
        {
            return Err("Native child ownership metadata is inconsistent".into());
        }
        let roots: Vec<PathBuf> = serde_json::from_value(metadata["canonicalRoots"].clone())
            .map_err(|_| "Native child roots are invalid")?;
        if super::super::tools::paths::canonical_roots(&roots)? != roots {
            return Err("Native child workspace roots changed".into());
        }
        Ok(roots)
    }
    pub fn native_task_worktree_intent(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child: &str,
    ) -> Result<Option<super::super::worktrees::WorktreeIntent>, String> {
        self.verify_native_task(cwd, root, run, task, child)?;
        let metadata = self
            .store
            .task_delegation(cwd, child, task)?
            .ok_or("Native child ownership metadata is missing")?;
        let Some(worktree) = metadata.get("worktree") else {
            return Ok(None);
        };
        let intent = self.worktrees.intent_from_metadata(worktree, task)?;
        let accepted = self
            .store
            .read(cwd, root)?
            .into_iter()
            .find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_task_accepted"
                    && r["event"]["task"]["taskId"] == task
            })
            .ok_or("Native task accepted record missing")?;
        self.worktrees.verify_owner_bindings(
            &intent,
            root,
            run,
            child,
            accepted["event"]["task"]["childRunId"]
                .as_str()
                .ok_or("Invalid child run identity")?,
            accepted["event"]["task"]["launchToolCallId"]
                .as_str()
                .ok_or("Invalid launch call identity")?,
        )?;
        Ok(Some(intent))
    }
    pub fn native_task_execution_roots(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child: &str,
    ) -> Result<Vec<PathBuf>, String> {
        match self.native_task_worktree_intent(cwd, root, run, task, child)? {
            Some(intent) => {
                Ok(vec![self.verified_native_task_tree(
                    cwd, root, run, task, child, &intent,
                )?])
            }
            None => self.verify_native_task(cwd, root, run, task, child),
        }
    }
    pub fn verified_native_task_tree(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child: &str,
        intent: &super::super::worktrees::WorktreeIntent,
    ) -> Result<PathBuf, String> {
        self.native_task_worktree_intent(cwd, root, run, task, child)?;
        let root_records = self.store.read(cwd, root)?;
        let prepared = root_records
            .iter()
            .find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_worktree_prepared"
                    && r["event"]["taskId"] == task
                    && r["event"]["childSessionId"] == child
                    && r["event"]["worktreeId"] == intent.worktree_id
            })
            .ok_or("Native child has no prepared root receipt")?;
        let expected = prepared["event"]["receipt"]["baselineSha256"]
            .as_str()
            .ok_or("Prepared baseline hash is missing")?;
        let child_records = self.store.read(cwd, child)?;
        if !child_records.iter().any(|r| {
            r["event"]["type"] == "delegation_worktree_prepared"
                && r["event"]["worktreeId"] == intent.worktree_id
                && r["event"]["receipt"]["baselineSha256"] == expected
        }) {
            return Err("Native child prepared receipt is inconsistent".into());
        }
        self.worktrees.verify_live_prepared(intent, expected)
    }
    pub fn native_task(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        offset: Option<u64>,
    ) -> Result<Value, String> {
        let snapshot = self.native_tasks(cwd, root, Some(run))?;
        let selected = snapshot["group"]["tasks"]
            .as_array()
            .and_then(|a| a.iter().find(|t| t["taskId"] == task))
            .ok_or("Native task not found")?
            .clone();
        let child = selected["childSessionId"]
            .as_str()
            .ok_or("Native child identity invalid")?;
        let roots = self.verify_native_task(cwd, root, run, task, child)?;
        let intent_result = self.native_task_worktree_intent(cwd, root, run, task, child);
        let records = self.store.read(cwd, root)?;
        let accepted = records
            .iter()
            .find(|r| {
                r["runId"] == run
                    && r["event"]["type"] == "delegation_task_accepted"
                    && r["event"]["task"]["taskId"] == task
            })
            .ok_or("Native launch record missing")?;
        let events = self.store.read(cwd, child)?;
        let detail_roots = intent_result
            .as_ref()
            .ok()
            .and_then(|intent| intent.as_ref())
            .map(|intent| {
                vec![self
                    .worktrees
                    .execution_root(intent)
                    .unwrap_or_else(|_| intent.tree())]
            })
            .unwrap_or(roots);
        let mut detail = json!({"task":selected,"prompt":accepted["event"]["prompt"],"context":accepted["event"]["context"],"provider":accepted["event"]["provider"],"roots":detail_roots,"engineEvents":events,"nativeRunActive":self.active(child)});
        match &intent_result {
            Ok(Some(intent)) => {
                let mut availability = self.worktrees.availability(intent);
                if let Err(error) =
                    self.verified_native_task_tree(cwd, root, run, task, child, intent)
                {
                    availability["worktreeAvailable"] = json!(false);
                    availability["worktreeError"] = json!(error);
                }
                if let (Some(baseline), Some(manifest)) = (
                    detail["task"]["result"]["changes"]["baselineSha256"].as_str(),
                    detail["task"]["result"]["changes"]["manifestSha256"].as_str(),
                ) {
                    if let Err(error) = self
                        .worktrees
                        .verify_saved_result(intent, baseline, manifest)
                    {
                        availability["savedChangesAvailable"] = json!(false);
                        availability["savedChangesError"] = json!(error);
                    }
                }
                detail["workspaceAvailability"] = availability;
            }
            Err(error) if accepted["event"]["delegation"].get("worktree").is_some() => {
                detail["workspaceAvailability"] = json!({"worktreeAvailable":false,"savedChangesAvailable":false,"worktreeError":error,"savedChangesError":error});
            }
            _ => {}
        }
        if let Some(offset) = offset {
            let file = self
                .store
                .directory(cwd, root)?
                .join("output")
                .join(format!("delegation-{task}.txt"));
            let bytes =
                std::fs::read(&file).map_err(|_| "Native task saved output is unavailable")?;
            if super::super::mcp::digest(&bytes)
                != selected["result"]["sha256"].as_str().unwrap_or("")
            {
                return Err("Native task saved output changed".into());
            }
            let text =
                std::str::from_utf8(&bytes).map_err(|_| "Native task output is invalid UTF-8")?;
            let start = usize::try_from(offset).map_err(|_| "Invalid result offset")?;
            if start > text.len() || !text.is_char_boundary(start) {
                return Err("Invalid UTF-8 result offset".into());
            }
            let mut end = (start + 16 * 1024).min(text.len());
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            detail["resultPage"] = json!({"text":&text[start..end],"totalBytes":text.len(),"nextOffset":if end<text.len(){Some(end)}else{None}});
        }
        Ok(detail)
    }
    pub fn cancel_native_task(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
    ) -> Result<Value, String> {
        if let Some(group) = self.live_group(cwd, root, run)? {
            return Ok(json!({"task":group.cancel(task)?}));
        }
        let detail = self.native_task(cwd, root, run, task, None)?;
        Ok(json!({"task":detail["task"]}))
    }
    /// `STEER_NATIVE_TASK`: one message from the user to a running child, read at its next step.
    pub fn steer_native_task(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child_session: &str,
        content: &str,
    ) -> Result<Value, String> {
        let (group, child) = self.steerable(cwd, root, run, task, child_session)?;
        let message = child.push_steer(content)?;
        group.push_steers(&child, &[]);
        Ok(json!({"message":message,"waiting":child.waiting_steers()}))
    }
    /// `CANCEL_NATIVE_TASK_STEER`: take back a message the child has not read yet.
    pub fn cancel_native_task_steer(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child_session: &str,
        message_id: &str,
    ) -> Result<Value, String> {
        let (group, child) = self.steerable(cwd, root, run, task, child_session)?;
        let message = child.withdraw_steer(message_id)?;
        group.push_steers(&child, &[]);
        Ok(json!({"message":message,"waiting":child.waiting_steers()}))
    }
    /// The live group and the child a message may go to: the exact child of this root run, still running.
    fn steerable(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child_session: &str,
    ) -> Result<(Arc<Group>, Arc<Child>), String> {
        let group = self
            .live_group(cwd, root, run)?
            .ok_or("This task is no longer running.")?;
        let child = group
            .child(task)
            .map_err(|_| "This task is no longer running.")?;
        if child.session_id != child_session || child.done.load(Ordering::SeqCst) {
            return Err("This task is no longer running.".into());
        }
        Ok((group, child))
    }
    #[allow(clippy::too_many_arguments)]
    pub fn answer_native_task(
        &self,
        cwd: &str,
        root: &str,
        run: &str,
        task: &str,
        child: &str,
        child_run: &str,
        request: &str,
        call: &str,
        approved: bool,
        network: bool,
        session: bool,
        reason: Option<String>,
    ) -> Result<(), String> {
        self.native_task_execution_roots(cwd, root, run, task, child)?;
        let group = self
            .live_group(cwd, root, run)?
            .ok_or("Native task group is no longer live")?;
        let owned = group.child(task)?;
        if owned.session_id != child
            || owned.run_id != child_run
            || owned.done.load(Ordering::SeqCst)
        {
            return Err("Native task permission identity is stale".into());
        }
        self.answer_inner(
            child,
            PermissionAnswer {
                always: false,
                run: child_run,
                request,
                call,
                approved,
                // Remembered under the child's own session and worktree, so it ends with the task.
                session,
                network,
                rule: None,
                // What the user typed on the child's card reaches the child's model, as on any card.
                reason: reason.filter(|_| !approved),
                secret: None,
            },
            true,
        )
    }
}
