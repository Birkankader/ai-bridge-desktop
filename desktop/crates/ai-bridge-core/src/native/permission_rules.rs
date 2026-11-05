//! User-created command prefix rules. Global only: this file is never read from a project.
//!
//! The file is app-owned (`native-permission-rules.json` in the data directory), written atomically.
//! A file that cannot be read or is not exactly the documented shape yields no rules and a notice:
//! it never crashes the turn and never widens the policy. Allow rules are created only by an
//! explicit choice on a command's permission card, deny rules only by an explicit addition in
//! Settings; nothing here ever adds one on its own.
//!
//! A broken file also means no deny rule is known. Refusing every command instead would make a stray
//! character in one file stop all work, so the turn goes on as it would with no rules at all: every
//! command that needs a card still gets one, and the notice says the rules are off.

use super::policy::{self, CommandRule, DenyRule};
use super::tool_approvals::{self, ApprovalMode, ToolGrant, ToolGroup};
use crate::{
    settings::atomic_json::{update_json_file, JsonUpdate},
    Paths,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A cap on the rules file, so a hand-edited or runaway file cannot make every approval walk an
/// unbounded list. Reaching it is reported; no rule is ever silently dropped.
pub(crate) const MAX_RULES: usize = 256;

/// A cap on the grants saved for every chat, for the same reason. Reaching it refuses the save.
pub(crate) const MAX_TOOL_GRANTS: usize = 256;

/// What the file holds. The version is checked, so a future shape is refused instead of guessed.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    version: u32,
    rules: Vec<CommandRule>,
    /// Commands refused before any card, in every mode. Absent in files of earlier releases, and
    /// left out when empty so those files keep their shape.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deny: Vec<DenyRule>,
    /// Per tool group, how often the card asks: `ask`, `chat` or `always`. A group not named is the
    /// default card. Absent in files of earlier releases and left out when empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    tools: BTreeMap<ToolGroup, ApprovalMode>,
    /// Exact MCP tools and resources, web hosts and web-search setups approved "in every chat".
    /// Absent in files of earlier releases and left out when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    grants: Vec<ToolGrant>,
}

fn unreadable(reason: &str) -> String {
    format!(
        "native-permission-rules.json is unusable ({reason}); no command rules, tool approval modes or saved grants apply"
    )
}

fn validate(rule: &CommandRule) -> Result<(), String> {
    if uuid::Uuid::parse_str(&rule.id).is_err()
        || rule.shell.trim().is_empty()
        || rule.shell.len() > 4096
        || rule.roots.is_empty()
        || rule.roots.len() > 16
        || rule.roots.iter().any(|root| root.is_empty())
        || rule.environment_sha256.len() != 64
        || !rule
            .environment_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
        || policy::prefix_words(&rule.prefix).is_none()
    {
        return Err(unreadable("a rule is malformed"));
    }
    Ok(())
}

fn validate_deny(rule: &DenyRule) -> Result<(), String> {
    if uuid::Uuid::parse_str(&rule.id).is_err() || policy::prefix_words(&rule.prefix).is_none() {
        return Err(unreadable("a deny rule is malformed"));
    }
    Ok(())
}

impl Document {
    fn empty() -> Document {
        Document {
            version: 1,
            rules: Vec::new(),
            deny: Vec::new(),
            tools: BTreeMap::new(),
            grants: Vec::new(),
        }
    }
    fn validated(self) -> Result<Document, String> {
        if self.version != 1 || self.rules.len() + self.deny.len() > MAX_RULES {
            return Err(unreadable("unsupported version or too many rules"));
        }
        if self.grants.len() > MAX_TOOL_GRANTS || self.grants.iter().any(|grant| !grant.valid()) {
            return Err(unreadable(
                "a saved grant is malformed or there are too many",
            ));
        }
        if self
            .tools
            .iter()
            .any(|(group, mode)| *mode == ApprovalMode::Always && !tool_approvals::may_save(*group))
        {
            return Err(unreadable("a tool group has a mode it does not offer"));
        }
        for rule in &self.rules {
            validate(rule)?;
        }
        for rule in &self.deny {
            validate_deny(rule)?;
        }
        Ok(self)
    }
    fn parse(text: &str) -> Result<Document, String> {
        let document: Document =
            serde_json::from_str(text).map_err(|error| unreadable(&error.to_string()))?;
        document.validated()
    }
}

fn from_map(map: Map<String, Value>) -> Result<Document, String> {
    // An absent or empty file is the documented empty document, not a broken one.
    if map.is_empty() {
        return Ok(Document::empty());
    }
    serde_json::from_value(Value::Object(map)).map_err(|error| unreadable(&error.to_string()))
}

fn into_map(document: Document) -> Result<Option<Map<String, Value>>, String> {
    Ok(Some(
        serde_json::to_value(document)
            .map_err(|error| error.to_string())?
            .as_object()
            .cloned()
            .unwrap_or_default(),
    ))
}

pub(crate) struct RuleStore {
    path: PathBuf,
}

impl RuleStore {
    pub(crate) fn new(paths: &Paths) -> RuleStore {
        RuleStore {
            path: paths.native_permission_rules_file(),
        }
    }

    fn read(&self) -> Result<Document, String> {
        match std::fs::read(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Document::empty()),
            Err(error) => Err(unreadable(&error.to_string())),
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                if text.trim().is_empty() {
                    Ok(Document::empty())
                } else {
                    Document::parse(&text)
                }
            }
        }
    }

    pub(crate) fn list(&self) -> Result<Vec<CommandRule>, String> {
        Ok(self.read()?.rules)
    }

    /// The rule that covers this command, if the whole file is readable and valid. `Err` is the
    /// notice the turn shows: the file is broken, so no rule may be applied.
    pub(crate) fn matching(
        &self,
        context: &policy::RuleContext<'_>,
    ) -> Result<Option<CommandRule>, String> {
        let document = self.read()?;
        Ok(document
            .rules
            .into_iter()
            .find(|rule| policy::rule_matches(rule, context)))
    }

    pub(crate) fn list_deny(&self) -> Result<Vec<DenyRule>, String> {
        Ok(self.read()?.deny)
    }

    /// The deny rule that refuses this command. `Err` is the notice of a broken file.
    pub(crate) fn denying(&self, command: &str, shell: &str) -> Result<Option<DenyRule>, String> {
        Ok(self
            .read()?
            .deny
            .into_iter()
            .find(|rule| policy::deny_matches(&rule.prefix, command, shell)))
    }

    /// Add one deny rule. A launcher is a fine thing to deny, so unlike an allow rule any plain
    /// words are taken. Adding the same words again returns the rule that is already there.
    pub(crate) async fn add_deny(&self, prefix: &str) -> Result<DenyRule, String> {
        let prefix = prefix.trim().to_owned();
        if policy::prefix_words(&prefix).is_none() {
            return Err(
                "A deny rule is a command and its first words, with no quotes or shell characters."
                    .into(),
            );
        }
        let rule = DenyRule {
            id: uuid::Uuid::new_v4().to_string(),
            prefix,
        };
        let added = std::sync::Arc::new(std::sync::Mutex::new(rule.clone()));
        let slot = added.clone();
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            if let Some(existing) = document
                .deny
                .iter()
                .find(|existing| existing.prefix.eq_ignore_ascii_case(&rule.prefix))
            {
                *slot.lock().unwrap_or_else(|poison| poison.into_inner()) = existing.clone();
                return Ok(None);
            }
            if document.rules.len() + document.deny.len() >= MAX_RULES {
                return Err(unreadable("unsupported version or too many rules"));
            }
            document.deny.push(rule);
            Ok(Some(
                serde_json::to_value(document)
                    .map_err(|error| error.to_string())?
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ))
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(added
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .clone()),
            JsonUpdate::Error(error) => Err(error),
        }
    }

    /// The group's mode and whether a grant saved for every chat covers `key`, from one read. A
    /// file that cannot be read is `Err(notice)`: every group is then the default card and no
    /// saved grant applies.
    pub(crate) fn tool_state(
        &self,
        group: ToolGroup,
        key: Option<&str>,
    ) -> Result<(Option<ApprovalMode>, bool), String> {
        let document = self.read()?;
        let saved = key.is_some_and(|key| {
            document
                .grants
                .iter()
                .any(|grant| grant.group == group && grant.key == key)
        });
        Ok((document.tools.get(&group).copied(), saved))
    }

    /// Every group that has a mode. A group not listed is the default card.
    pub(crate) fn tool_modes(&self) -> Result<BTreeMap<ToolGroup, ApprovalMode>, String> {
        Ok(self.read()?.tools)
    }

    /// The grants saved for every chat, oldest first.
    pub(crate) fn list_grants(&self) -> Result<Vec<ToolGrant>, String> {
        Ok(self.read()?.grants)
    }

    /// Set one group's mode; `None` is the default card and removes the key. A mode the group does
    /// not offer is refused, and a file that cannot be read is left exactly as it was.
    pub(crate) async fn set_tool_mode(
        &self,
        group: ToolGroup,
        mode: Option<ApprovalMode>,
    ) -> Result<(), String> {
        if mode == Some(ApprovalMode::Always) && !tool_approvals::may_save(group) {
            return Err("This kind of tool cannot be allowed for every chat.".into());
        }
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            let before = document.tools.get(&group).copied();
            if before == mode {
                return Ok(None);
            }
            match mode {
                Some(mode) => {
                    document.tools.insert(group, mode);
                }
                None => {
                    document.tools.remove(&group);
                }
            }
            into_map(document)
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(()),
            JsonUpdate::Error(error) => Err(error),
        }
    }

    /// Save one grant for every chat. The same group and key again is a no-op; reaching the cap
    /// refuses the save, and nothing is dropped to make room.
    pub(crate) async fn save_grant(
        &self,
        group: ToolGroup,
        key: &str,
        label: &str,
    ) -> Result<(), String> {
        let grant = ToolGrant {
            id: uuid::Uuid::new_v4().to_string(),
            group,
            key: key.to_owned(),
            label: label.to_owned(),
            created_at: crate::time::iso_now(),
        };
        if !grant.valid() {
            return Err("This approval cannot be kept for every chat.".into());
        }
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            if document
                .grants
                .iter()
                .any(|existing| existing.group == grant.group && existing.key == grant.key)
            {
                return Ok(None);
            }
            if document.grants.len() >= MAX_TOOL_GRANTS {
                return Err(format!(
                    "{MAX_TOOL_GRANTS} approvals are already kept for every chat. Delete one in Settings › Permissions first."
                ));
            }
            document.grants.push(grant);
            into_map(document)
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(()),
            JsonUpdate::Error(error) => Err(error),
        }
    }

    /// Delete exactly one saved grant. A file that cannot be read is refused, never rewritten.
    pub(crate) async fn delete_grant(&self, id: &str) -> Result<(), String> {
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            let before = document.grants.len();
            document.grants.retain(|grant| grant.id != id);
            if document.grants.len() == before {
                return Ok(None);
            }
            into_map(document)
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(()),
            JsonUpdate::Error(error) => Err(error),
        }
    }

    pub(crate) async fn add(&self, rule: CommandRule) -> Result<(), String> {
        validate(&rule)?;
        if let Some(reason) = policy::rule_prefix_refusal(&rule.prefix) {
            return Err(reason);
        }
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            if document.rules.len() + document.deny.len() >= MAX_RULES {
                return Err(unreadable("unsupported version or too many rules"));
            }
            document.rules.push(rule);
            Ok(Some(
                serde_json::to_value(document)
                    .map_err(|error| error.to_string())?
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ))
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(()),
            JsonUpdate::Error(error) => Err(error),
        }
    }

    /// Deleting never rewrites a file it could not read: the update refuses an unreadable file.
    pub(crate) async fn delete(&self, id: &str) -> Result<(), String> {
        let result = update_json_file(&self.path, move |current| {
            let mut document = from_map(current)?.validated()?;
            document.rules.retain(|rule| rule.id != id);
            document.deny.retain(|rule| rule.id != id);
            Ok(Some(
                serde_json::to_value(document)
                    .map_err(|error| error.to_string())?
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ))
        })
        .await;
        match result {
            JsonUpdate::Ok => Ok(()),
            JsonUpdate::Error(error) => Err(error),
        }
    }
}

/// A rule as the settings list shows it. The environment digest stays out of the visible list but
/// the id is needed to delete exactly one row. A rule that is an open launcher stays in the file,
/// is listed as inactive with the reason the core refuses it, and matches nothing.
pub(crate) fn public_rules(rules: &[CommandRule]) -> Vec<Value> {
    rules
        .iter()
        .map(|rule| {
            let inactive = policy::rule_prefix_refusal(&rule.prefix);
            serde_json::json!({
                "id": rule.id,
                "prefix": rule.prefix,
                "shell": rule.shell,
                "roots": rule.roots,
                "active": inactive.is_none(),
                "reason": inactive,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    fn rule(prefix: &str) -> CommandRule {
        CommandRule {
            id: uuid::Uuid::new_v4().to_string(),
            shell: "/shell/powershell".into(),
            prefix: prefix.into(),
            roots: vec!["/w".into()],
            environment_sha256: "a".repeat(64),
        }
    }

    fn context<'a>(
        command: &'a str,
        roots: &'a [PathBuf],
        cwd: &'a Path,
        env: &'a str,
    ) -> policy::RuleContext<'a> {
        policy::RuleContext {
            shell: "/shell/powershell",
            roots,
            cwd,
            environment_sha256: env,
            command,
            network_allowed: false,
        }
    }

    fn store(home: &Path) -> RuleStore {
        RuleStore::new(&Paths::new(home))
    }

    #[tokio::test]
    async fn a_rule_is_saved_listed_matched_and_deleted() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let first = rule("cargo test");
        let second = rule("cargo build");
        store.add(first.clone()).await.unwrap();
        store.add(second.clone()).await.unwrap();
        assert_eq!(store.list().unwrap(), vec![first.clone(), second.clone()]);
        let roots = [PathBuf::from("/w")];
        let env = "a".repeat(64);
        let matched = store
            .matching(&context(
                "cargo test --release",
                &roots,
                Path::new("/w/sub"),
                &env,
            ))
            .unwrap();
        assert_eq!(matched, Some(first.clone()));
        // A command that is not one simple command never matches, even under its prefix.
        assert_eq!(
            store
                .matching(&context(
                    "cargo test; rm -rf /",
                    &roots,
                    Path::new("/w/sub"),
                    &env,
                ))
                .unwrap(),
            None
        );
        store.delete(&first.id).await.unwrap();
        assert_eq!(store.list().unwrap(), vec![second]);
    }

    #[tokio::test]
    async fn a_broken_file_yields_no_rules_and_never_a_widened_policy() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        std::fs::create_dir_all(home.path().join(".ai-bridge")).unwrap();
        std::fs::write(
            home.path()
                .join(".ai-bridge")
                .join("native-permission-rules.json"),
            "{\"version\":1,\"rules\":[{\"id\":\"not-a-uuid\"}]}",
        )
        .unwrap();
        assert!(store.list().is_err());
        let roots = [PathBuf::from("/w")];
        let env = "a".repeat(64);
        assert!(store
            .matching(&context("cargo test", &roots, Path::new("/w"), &env))
            .is_err());
        // A delete refuses to rewrite a file it could not read.
        assert!(store.delete("anything").await.is_err());
        assert_eq!(
            std::fs::read_to_string(
                home.path()
                    .join(".ai-bridge")
                    .join("native-permission-rules.json")
            )
            .unwrap(),
            "{\"version\":1,\"rules\":[{\"id\":\"not-a-uuid\"}]}"
        );
    }

    #[test]
    fn an_unknown_version_or_extra_field_is_unreadable() {
        assert!(Document::parse(r#"{"version":2,"rules":[]}"#).is_err());
        assert!(Document::parse(r#"{"version":1,"rules":[],"extra":true}"#).is_err());
        assert!(Document::parse(r#"{"version":1,"rules":[{"id":"x"}]}"#).is_err());
        assert!(Document::parse(r#"{}"#).is_err());
    }

    #[test]
    fn the_public_list_hides_the_environment_digest() {
        let listed = public_rules(&[rule("cargo test")]);
        assert_eq!(listed[0]["prefix"], json!("cargo test"));
        assert_eq!(listed[0]["active"], json!(true));
        assert!(listed[0].get("environmentSha256").is_none());
    }

    #[tokio::test]
    async fn an_open_launcher_rule_is_refused_and_a_saved_one_lists_inactive() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        // The core refuses to store a one-word launcher or a launcher followed by a flag.
        assert!(store.add(rule("python")).await.is_err());
        assert!(store.add(rule("python -c x")).await.is_err());
        assert!(store.add(rule("cmd /c dir")).await.is_err());
        // A rule already in the file stays there, is listed as inactive with its reason, and
        // matches nothing.
        let saved = rule("python");
        std::fs::create_dir_all(home.path().join(".ai-bridge")).unwrap();
        std::fs::write(
            home.path()
                .join(".ai-bridge")
                .join("native-permission-rules.json"),
            json!({"version": 1, "rules": [saved]}).to_string(),
        )
        .unwrap();
        let listed = public_rules(&store.list().unwrap());
        assert_eq!(listed[0]["active"], json!(false));
        assert!(listed[0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("python")));
        let roots = [PathBuf::from("/w")];
        assert_eq!(
            store
                .matching(&context(
                    "python script.py",
                    &roots,
                    Path::new("/w/sub"),
                    &"a".repeat(64),
                ))
                .unwrap(),
            None
        );
    }

    #[test]
    fn a_file_of_an_earlier_release_reads_and_keeps_its_shape() {
        let saved = rule("cargo test");
        let old = json!({"version": 1, "rules": [saved]}).to_string();
        let document = Document::parse(&old).unwrap();
        assert!(document.deny.is_empty());
        let written = serde_json::to_value(&document).unwrap();
        assert!(written.get("deny").is_none());
        assert_eq!(written["rules"][0]["prefix"], json!("cargo test"));
    }

    #[test]
    fn a_malformed_deny_rule_makes_the_file_unreadable() {
        let id = uuid::Uuid::new_v4();
        assert!(Document::parse(&format!(
            r#"{{"version":1,"rules":[],"deny":[{{"id":"{id}","prefix":"rm -rf"}}]}}"#
        ))
        .is_ok());
        assert!(
            Document::parse(r#"{"version":1,"rules":[],"deny":[{"id":"x","prefix":"rm"}]}"#)
                .is_err()
        );
        assert!(Document::parse(&format!(
            r#"{{"version":1,"rules":[],"deny":[{{"id":"{id}","prefix":"rm; x"}}]}}"#
        ))
        .is_err());
        assert!(Document::parse(&format!(
            r#"{{"version":1,"rules":[],"deny":[{{"id":"{id}","prefix":"rm","extra":1}}]}}"#
        ))
        .is_err());
    }

    #[tokio::test]
    async fn a_deny_rule_is_added_listed_matched_and_deleted() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let denied = store.add_deny("  rm -rf ").await.unwrap();
        assert_eq!(denied.prefix, "rm -rf");
        // A launcher is refused as an allow rule and is fine as a deny rule.
        assert!(store.add_deny("python").await.is_ok());
        // The same words again are the same rule, not a second row.
        assert_eq!(store.add_deny("RM -RF").await.unwrap().id, denied.id);
        assert_eq!(store.list_deny().unwrap().len(), 2);
        assert!(store.add_deny("rm; x").await.is_err());
        assert!(store.add_deny("   ").await.is_err());
        // An allow rule sits next to it and is not touched by either.
        let allowed = rule("cargo test");
        store.add(allowed.clone()).await.unwrap();
        assert_eq!(
            store.denying("rm -rf x", "/bin/bash").unwrap(),
            Some(denied.clone())
        );
        assert_eq!(store.denying("rm a.txt", "/bin/bash").unwrap(), None);
        store.delete(&denied.id).await.unwrap();
        assert_eq!(store.denying("rm -rf x", "/bin/bash").unwrap(), None);
        assert_eq!(store.list().unwrap(), vec![allowed]);
    }

    #[tokio::test]
    async fn a_broken_file_gives_a_notice_and_is_not_rewritten_by_a_deny_rule() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let file = home
            .path()
            .join(".ai-bridge")
            .join("native-permission-rules.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let broken = r#"{"version":1,"rules":[],"deny":[{"id":"x","prefix":"rm"}]}"#;
        std::fs::write(&file, broken).unwrap();
        assert!(store.denying("rm x", "/bin/bash").is_err());
        assert!(store.list_deny().is_err());
        assert!(store.add_deny("git push").await.is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
    }

    fn rules_file(home: &Path) -> PathBuf {
        home.join(".ai-bridge").join("native-permission-rules.json")
    }

    fn written(home: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(rules_file(home)).unwrap()).unwrap()
    }

    #[tokio::test]
    async fn modes_and_grants_round_trip_next_to_the_rules() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let allowed = rule("cargo test");
        store.add(allowed.clone()).await.unwrap();
        store
            .set_tool_mode(ToolGroup::Mcp, Some(ApprovalMode::Always))
            .await
            .unwrap();
        store
            .set_tool_mode(ToolGroup::Git, Some(ApprovalMode::Ask))
            .await
            .unwrap();
        store
            .save_grant(ToolGroup::Mcp, "srv:1:cat:tool", "github · create_issue")
            .await
            .unwrap();
        let modes = store.tool_modes().unwrap();
        assert_eq!(modes.get(&ToolGroup::Mcp), Some(&ApprovalMode::Always));
        assert_eq!(modes.get(&ToolGroup::Git), Some(&ApprovalMode::Ask));
        assert_eq!(modes.len(), 2);
        let grants = store.list_grants().unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].label, "github · create_issue");
        assert!(uuid::Uuid::parse_str(&grants[0].id).is_ok());
        // The rules next to them are untouched.
        assert_eq!(store.list().unwrap(), vec![allowed]);
        let file = written(home.path());
        assert_eq!(file["tools"], json!({"mcp": "always", "git": "ask"}));
        assert_eq!(file["grants"][0]["group"], json!("mcp"));
        assert_eq!(file["grants"][0]["key"], json!("srv:1:cat:tool"));
        assert!(file["grants"][0]["createdAt"].is_string());
        // A rule added later keeps the modes and grants.
        store.add(rule("cargo build")).await.unwrap();
        assert_eq!(store.tool_modes().unwrap().len(), 2);
        assert_eq!(store.list_grants().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_file_without_modes_or_grants_is_written_back_without_them() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        store.add(rule("cargo test")).await.unwrap();
        store.add(rule("cargo build")).await.unwrap();
        let file = written(home.path());
        assert!(file.get("tools").is_none());
        assert!(file.get("grants").is_none());
        // The default removes the key, and an emptied map leaves the file as it was.
        store
            .set_tool_mode(ToolGroup::Mcp, Some(ApprovalMode::Chat))
            .await
            .unwrap();
        assert!(written(home.path()).get("tools").is_some());
        store.set_tool_mode(ToolGroup::Mcp, None).await.unwrap();
        assert_eq!(written(home.path()), file);
    }

    #[test]
    fn an_unknown_group_mode_or_unoffered_mode_is_unreadable() {
        assert!(Document::parse(r#"{"version":1,"rules":[],"tools":{"mcp":"always"}}"#).is_ok());
        assert!(Document::parse(r#"{"version":1,"rules":[],"tools":{"nope":"ask"}}"#).is_err());
        assert!(Document::parse(r#"{"version":1,"rules":[],"tools":{"mcp":"nope"}}"#).is_err());
        assert!(Document::parse(r#"{"version":1,"rules":[],"tools":{"mcp":"default"}}"#).is_err());
        for group in ["edits", "commands", "git"] {
            assert!(Document::parse(&format!(
                r#"{{"version":1,"rules":[],"tools":{{"{group}":"always"}}}}"#
            ))
            .is_err());
            assert!(Document::parse(&format!(
                r#"{{"version":1,"rules":[],"tools":{{"{group}":"chat"}}}}"#
            ))
            .is_ok());
        }
    }

    #[test]
    fn a_malformed_grant_makes_the_file_unreadable() {
        let id = uuid::Uuid::new_v4();
        let grant = |group: &str, key: &str, label: &str, at: &str| {
            format!(
                r#"{{"version":1,"rules":[],"grants":[{{"id":"{id}","group":"{group}","key":"{key}","label":"{label}","createdAt":"{at}"}}]}}"#
            )
        };
        assert!(Document::parse(&grant("mcp", "k", "l", "2026-11-06T10:00:00Z")).is_ok());
        // A group that cannot keep a grant, an empty key or label, a bad date and a bad id.
        assert!(Document::parse(&grant("commands", "k", "l", "2026-11-06T10:00:00Z")).is_err());
        assert!(Document::parse(&grant("mcp", "", "l", "2026-11-06T10:00:00Z")).is_err());
        assert!(Document::parse(&grant("mcp", "k", "", "2026-11-06T10:00:00Z")).is_err());
        assert!(Document::parse(&grant("mcp", "k", "l", "yesterday")).is_err());
        assert!(Document::parse(
            r#"{"version":1,"rules":[],"grants":[{"id":"x","group":"mcp","key":"k","label":"l","createdAt":"2026-11-06T10:00:00Z"}]}"#
        )
        .is_err());
        assert!(Document::parse(&format!(
            r#"{{"version":1,"rules":[],"grants":[{{"id":"{id}","group":"mcp","key":"k","label":"l","createdAt":"2026-11-06T10:00:00Z","extra":1}}]}}"#
        ))
        .is_err());
    }

    #[tokio::test]
    async fn a_broken_file_is_not_rewritten_by_a_mode_or_a_grant() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        std::fs::create_dir_all(home.path().join(".ai-bridge")).unwrap();
        let broken = r#"{"version":1,"rules":[],"tools":{"commands":"always"}}"#;
        std::fs::write(rules_file(home.path()), broken).unwrap();
        assert!(store.tool_modes().is_err());
        assert!(store.list_grants().is_err());
        assert!(store.tool_state(ToolGroup::Mcp, Some("k")).is_err());
        assert!(store
            .set_tool_mode(ToolGroup::Mcp, Some(ApprovalMode::Ask))
            .await
            .is_err());
        assert!(store.save_grant(ToolGroup::Mcp, "k", "l").await.is_err());
        assert!(store.delete_grant("anything").await.is_err());
        assert!(store.add(rule("cargo test")).await.is_err());
        assert_eq!(
            std::fs::read_to_string(rules_file(home.path())).unwrap(),
            broken
        );
    }

    #[tokio::test]
    async fn always_is_refused_for_edits_commands_and_git() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        for group in [ToolGroup::Edits, ToolGroup::Commands, ToolGroup::Git] {
            assert!(store
                .set_tool_mode(group, Some(ApprovalMode::Always))
                .await
                .is_err());
            assert!(store
                .set_tool_mode(group, Some(ApprovalMode::Chat))
                .await
                .is_ok());
        }
        assert!(store
            .save_grant(ToolGroup::Commands, "k", "l")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn saving_the_same_grant_twice_keeps_one_and_delete_removes_exactly_one() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        store
            .save_grant(ToolGroup::WebFetch, "a.com", "a.com")
            .await
            .unwrap();
        store
            .save_grant(ToolGroup::WebFetch, "a.com", "a.com")
            .await
            .unwrap();
        store
            .save_grant(ToolGroup::WebFetch, "b.com", "b.com")
            .await
            .unwrap();
        // The same key in another group is another grant.
        store
            .save_grant(ToolGroup::Mcp, "a.com", "mcp a")
            .await
            .unwrap();
        let grants = store.list_grants().unwrap();
        assert_eq!(grants.len(), 3);
        store.delete_grant(&grants[0].id).await.unwrap();
        let left = store.list_grants().unwrap();
        assert_eq!(left.len(), 2);
        assert!(left.iter().all(|grant| grant.id != grants[0].id));
        // An id that is not there changes nothing.
        store.delete_grant("missing").await.unwrap();
        assert_eq!(store.list_grants().unwrap(), left);
    }

    #[tokio::test]
    async fn reaching_the_grant_cap_refuses_the_save() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        let grants: Vec<Value> = (0..MAX_TOOL_GRANTS)
            .map(|index| {
                json!({
                    "id": uuid::Uuid::new_v4().to_string(),
                    "group": "mcp",
                    "key": format!("k{index}"),
                    "label": "l",
                    "createdAt": "2026-11-06T10:00:00Z",
                })
            })
            .collect();
        std::fs::create_dir_all(home.path().join(".ai-bridge")).unwrap();
        std::fs::write(
            rules_file(home.path()),
            json!({"version": 1, "rules": [], "grants": grants}).to_string(),
        )
        .unwrap();
        assert_eq!(store.list_grants().unwrap().len(), MAX_TOOL_GRANTS);
        assert!(store.save_grant(ToolGroup::Mcp, "new", "l").await.is_err());
        assert_eq!(store.list_grants().unwrap().len(), MAX_TOOL_GRANTS);
        // The same one again is still a quiet no-op.
        assert!(store.save_grant(ToolGroup::Mcp, "k0", "l").await.is_ok());
    }
}
