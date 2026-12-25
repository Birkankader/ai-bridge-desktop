//! How often the built-in agent asks before a tool runs: the user's per-group approval modes and
//! the grants a card saved for every chat (Settings › Permissions › Tool approvals).
//!
//! Everything here is a choice the user made and is read from `native-permission-rules.json`
//! (global only, never from a project). A group with no mode is the default card, exactly as
//! before. A file that cannot be read means every group is default, no saved grant applies and one
//! notice per run; it is never rewritten and never widens anything. The approval sites in
//! `native/mod.rs` and `native/mcp/execution.rs` only ask `policy` and act on the answer.

use super::permission_rules::RuleStore;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A kind of tool the user can give one approval mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ToolGroup {
    Edits,
    Commands,
    Git,
    WebFetch,
    WebSearch,
    Mcp,
}

/// The modes other than the default, which is the absence of a choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ApprovalMode {
    /// The card never offers "for this chat", and an earlier chat grant is ignored.
    Ask,
    /// The card's allow button remembers the exact grant for the rest of the chat.
    Chat,
    /// The card's allow button saves a grant for every chat. Only groups that `may_save`.
    Always,
}

impl ToolGroup {
    pub(crate) fn id(self) -> &'static str {
        match self {
            ToolGroup::Edits => "edits",
            ToolGroup::Commands => "commands",
            ToolGroup::Git => "git",
            ToolGroup::WebFetch => "webFetch",
            ToolGroup::WebSearch => "webSearch",
            ToolGroup::Mcp => "mcp",
        }
    }
    pub(crate) fn parse(id: &str) -> Option<ToolGroup> {
        [
            ToolGroup::Edits,
            ToolGroup::Commands,
            ToolGroup::Git,
            ToolGroup::WebFetch,
            ToolGroup::WebSearch,
            ToolGroup::Mcp,
        ]
        .into_iter()
        .find(|group| group.id() == id)
    }
}

impl ApprovalMode {
    pub(crate) fn parse(id: &str) -> Option<ApprovalMode> {
        match id {
            "ask" => Some(ApprovalMode::Ask),
            "chat" => Some(ApprovalMode::Chat),
            "always" => Some(ApprovalMode::Always),
            _ => None,
        }
    }
}

/// The group of a built-in tool. MCP tools and resources are decided by the MCP path, which names
/// `ToolGroup::Mcp` itself, so they are not listed here.
pub(crate) fn group_of(tool: &str) -> Option<ToolGroup> {
    match tool {
        "edit_file" | "write_file" | "apply_patch" | "apply_task_result" => Some(ToolGroup::Edits),
        "run_command" | "start_process" => Some(ToolGroup::Commands),
        "git_add" | "git_commit" | "git_create_branch" | "git_switch" => Some(ToolGroup::Git),
        "web_fetch" => Some(ToolGroup::WebFetch),
        "web_search" => Some(ToolGroup::WebSearch),
        _ => None,
    }
}

/// Only the groups whose identity is exact and whose reach is bounded may keep a grant for every
/// chat. An edit, a command or a Git change is never kept beyond its chat: that is accept-edits
/// mode and command rules, which are separate explicit choices.
pub(crate) fn may_save(group: ToolGroup) -> bool {
    matches!(
        group,
        ToolGroup::WebFetch | ToolGroup::WebSearch | ToolGroup::Mcp
    )
}

/// The longest key and label a saved grant may hold.
pub(crate) const MAX_KEY_BYTES: usize = 4096;
pub(crate) const MAX_LABEL_CHARS: usize = 512;

/// One grant saved for every chat, as the file holds it. The key is the same exact identity the
/// per-chat grant uses, so a changed server configuration, tool list or search setup asks again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ToolGrant {
    pub id: String,
    pub group: ToolGroup,
    pub key: String,
    pub label: String,
    pub created_at: String,
}

impl ToolGrant {
    pub(crate) fn valid(&self) -> bool {
        uuid::Uuid::parse_str(&self.id).is_ok()
            && may_save(self.group)
            && !self.key.is_empty()
            && self.key.len() <= MAX_KEY_BYTES
            && !self.label.is_empty()
            && self.label.chars().count() <= MAX_LABEL_CHARS
            && crate::time::millis_from_iso(&self.created_at).is_some()
    }
}

/// What an open card may save for every chat. Carried by the pending request, so an answer can
/// only keep the identity the user was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedGrant {
    pub group: ToolGroup,
    pub key: String,
    pub label: String,
}

/// What the approval site needs, read once per gated call.
#[derive(Default)]
pub(crate) struct Policy {
    /// The group's mode; `None` is the default card.
    pub mode: Option<ApprovalMode>,
    /// A grant saved for every chat covers this exact identity.
    pub saved: bool,
    /// The notice of a file that could not be read; the turn shows it once.
    pub notice: Option<String>,
    child: bool,
}

impl Policy {
    pub(crate) fn asks_every_time(&self) -> bool {
        self.mode == Some(ApprovalMode::Ask)
    }
    pub(crate) fn remembers_for_chat(&self) -> bool {
        self.mode == Some(ApprovalMode::Chat)
    }
    pub(crate) fn saves_on_approval(&self) -> bool {
        self.mode == Some(ApprovalMode::Always)
    }
    /// The grant an open card may save for every chat, or `None` when the card must not offer it:
    /// a group that cannot, no usable key, a delegated child, or a mode that asks every time.
    pub(crate) fn offer(
        &self,
        group: Option<ToolGroup>,
        key: Option<&str>,
        label: String,
    ) -> Option<SavedGrant> {
        let group = group.filter(|group| may_save(*group))?;
        let key = key.filter(|key| !key.is_empty() && key.len() <= MAX_KEY_BYTES)?;
        if self.child || self.asks_every_time() {
            return None;
        }
        Some(SavedGrant {
            group,
            key: key.to_owned(),
            label: clip_label(&label),
        })
    }
    /// The mode as the card shows it (`approvalMode`), absent for the default.
    pub(crate) fn card_mode(&self) -> Option<&'static str> {
        match self.mode? {
            ApprovalMode::Ask => Some("ask"),
            ApprovalMode::Chat => Some("chat"),
            ApprovalMode::Always => Some("always"),
        }
    }
}

/// Read the group's mode and whether a saved grant covers `key`, from one read of the file.
///
/// A delegated child never uses a saved grant and never saves one: its own card is the documented
/// guarantee, as with command rules. It keeps `ask`, and an `always` group behaves as `chat` for
/// it (the approval is remembered for that task only). A saved grant is honoured in every mode
/// except `ask`.
pub(crate) fn policy(
    rules: &RuleStore,
    group: ToolGroup,
    key: Option<&str>,
    child: bool,
) -> Policy {
    let key = key.filter(|_| may_save(group) && !child);
    match rules.tool_state(group, key) {
        Ok((mode, saved)) => {
            let mode = match mode {
                Some(ApprovalMode::Always) if child => Some(ApprovalMode::Chat),
                other => other,
            };
            Policy {
                saved: saved && mode != Some(ApprovalMode::Ask),
                mode,
                notice: None,
                child,
            }
        }
        Err(notice) => Policy {
            mode: None,
            saved: false,
            notice: Some(notice),
            child,
        },
    }
}

fn clip_label(label: &str) -> String {
    let label = label.trim();
    let clipped: String = label.chars().take(MAX_LABEL_CHARS).collect();
    if clipped.is_empty() {
        "unnamed".to_owned()
    } else {
        clipped
    }
}

/// A short name for a grant in Settings, from the preview of the card it was made on.
pub(crate) fn label_for(tool: &str, preview: &Value) -> String {
    let text = |field: &str| preview[field].as_str().unwrap_or("").trim().to_owned();
    let label = match tool {
        "web_fetch" => text("host"),
        "web_search" => [text("provider"), text("fallback")]
            .into_iter()
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        "mcp_resource" | "read_mcp_resource" => {
            format!("{} · {}", text("serverName"), text("uri"))
        }
        _ => format!("{} · {}", text("serverName"), text("originalToolName")),
    };
    clip_label(&label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paths;
    use serde_json::json;

    fn store(home: &std::path::Path) -> RuleStore {
        RuleStore::new(&Paths::new(home))
    }

    fn write(home: &std::path::Path, text: &str) {
        let dir = home.join(".ai-bridge");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("native-permission-rules.json"), text).unwrap();
    }

    #[test]
    fn every_tool_is_in_the_documented_group() {
        for tool in [
            "edit_file",
            "write_file",
            "apply_patch",
            "apply_task_result",
        ] {
            assert_eq!(group_of(tool), Some(ToolGroup::Edits), "{tool}");
        }
        for tool in ["run_command", "start_process"] {
            assert_eq!(group_of(tool), Some(ToolGroup::Commands), "{tool}");
        }
        for tool in ["git_add", "git_commit", "git_create_branch", "git_switch"] {
            assert_eq!(group_of(tool), Some(ToolGroup::Git), "{tool}");
        }
        assert_eq!(group_of("web_fetch"), Some(ToolGroup::WebFetch));
        assert_eq!(group_of("web_search"), Some(ToolGroup::WebSearch));
        // MCP is decided by the MCP path; sampling and everything else has no group.
        for tool in [
            "mcp_sampling",
            "read_file",
            "request_secret",
            "ask_user",
            "mcp__a__b",
        ] {
            assert_eq!(group_of(tool), None, "{tool}");
        }
    }

    #[test]
    fn only_the_three_bounded_groups_may_keep_a_grant() {
        for group in [ToolGroup::Edits, ToolGroup::Commands, ToolGroup::Git] {
            assert!(!may_save(group));
        }
        for group in [ToolGroup::WebFetch, ToolGroup::WebSearch, ToolGroup::Mcp] {
            assert!(may_save(group));
        }
    }

    #[test]
    fn ids_round_trip() {
        for id in ["edits", "commands", "git", "webFetch", "webSearch", "mcp"] {
            assert_eq!(ToolGroup::parse(id).unwrap().id(), id);
        }
        assert_eq!(ToolGroup::parse("web_fetch"), None);
        assert_eq!(ApprovalMode::parse("always"), Some(ApprovalMode::Always));
        assert_eq!(ApprovalMode::parse("default"), None);
    }

    #[tokio::test]
    async fn a_missing_file_is_the_default_card() {
        let home = tempfile::tempdir().unwrap();
        let policy = policy(&store(home.path()), ToolGroup::Mcp, Some("k"), false);
        assert_eq!(policy.mode, None);
        assert!(!policy.saved);
        assert!(policy.notice.is_none());
    }

    #[tokio::test]
    async fn a_broken_file_is_default_with_a_notice_and_no_saved_grant() {
        let home = tempfile::tempdir().unwrap();
        write(home.path(), "{ broken");
        let policy = policy(&store(home.path()), ToolGroup::Mcp, Some("k"), false);
        assert_eq!(policy.mode, None);
        assert!(!policy.saved);
        assert!(policy.notice.is_some());
        assert_eq!(
            std::fs::read_to_string(
                home.path()
                    .join(".ai-bridge")
                    .join("native-permission-rules.json")
            )
            .unwrap(),
            "{ broken"
        );
    }

    #[tokio::test]
    async fn ask_ignores_a_saved_grant_and_the_card_offers_nothing_to_keep() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        store
            .save_grant(ToolGroup::Mcp, "k", "server · tool")
            .await
            .unwrap();
        let default = policy(&store, ToolGroup::Mcp, Some("k"), false);
        assert!(default.saved);
        store
            .set_tool_mode(ToolGroup::Mcp, Some(ApprovalMode::Ask))
            .await
            .unwrap();
        let ask = policy(&store, ToolGroup::Mcp, Some("k"), false);
        assert_eq!(ask.mode, Some(ApprovalMode::Ask));
        assert!(!ask.saved);
        assert!(ask
            .offer(Some(ToolGroup::Mcp), Some("k"), "x".into())
            .is_none());
        // The grant is not deleted: leaving `ask` brings it back.
        store.set_tool_mode(ToolGroup::Mcp, None).await.unwrap();
        assert!(policy(&store, ToolGroup::Mcp, Some("k"), false).saved);
    }

    #[tokio::test]
    async fn a_saved_grant_covers_only_its_exact_key() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        store
            .save_grant(ToolGroup::Mcp, "srv:1:cat:tool", "srv · tool")
            .await
            .unwrap();
        assert!(policy(&store, ToolGroup::Mcp, Some("srv:1:cat:tool"), false).saved);
        // A changed configuration revision or catalogue revision is a different key.
        assert!(!policy(&store, ToolGroup::Mcp, Some("srv:2:cat:tool"), false).saved);
        assert!(!policy(&store, ToolGroup::Mcp, Some("srv:1:other:tool"), false).saved);
        // The group is part of the identity.
        assert!(!policy(&store, ToolGroup::WebFetch, Some("srv:1:cat:tool"), false).saved);
        assert!(!policy(&store, ToolGroup::Mcp, None, false).saved);
    }

    #[tokio::test]
    async fn a_child_never_uses_or_offers_a_saved_grant() {
        let home = tempfile::tempdir().unwrap();
        let store = store(home.path());
        store
            .save_grant(ToolGroup::WebFetch, "example.com", "example.com")
            .await
            .unwrap();
        store
            .set_tool_mode(ToolGroup::WebFetch, Some(ApprovalMode::Always))
            .await
            .unwrap();
        let child = policy(&store, ToolGroup::WebFetch, Some("example.com"), true);
        assert!(!child.saved);
        // The child remembers for its own task, like "for this task" does today.
        assert_eq!(child.mode, Some(ApprovalMode::Chat));
        assert!(child
            .offer(Some(ToolGroup::WebFetch), Some("example.com"), "x".into())
            .is_none());
        let parent = policy(&store, ToolGroup::WebFetch, Some("example.com"), false);
        assert!(parent.saved);
        assert!(parent
            .offer(Some(ToolGroup::WebFetch), Some("example.com"), "x".into())
            .is_some());
    }

    #[test]
    fn a_card_offers_to_keep_only_a_bounded_exact_identity() {
        let policy = Policy::default();
        assert!(policy
            .offer(Some(ToolGroup::Edits), Some("k"), "x".into())
            .is_none());
        assert!(policy
            .offer(Some(ToolGroup::Commands), Some("k"), "x".into())
            .is_none());
        assert!(policy.offer(None, Some("k"), "x".into()).is_none());
        assert!(policy
            .offer(Some(ToolGroup::WebFetch), Some(""), "x".into())
            .is_none());
        assert!(policy
            .offer(Some(ToolGroup::WebFetch), None, "x".into())
            .is_none());
        let too_long = "k".repeat(MAX_KEY_BYTES + 1);
        assert!(policy
            .offer(Some(ToolGroup::Mcp), Some(&too_long), "x".into())
            .is_none());
        let offered = policy
            .offer(Some(ToolGroup::Mcp), Some("k"), "  a · b ".into())
            .unwrap();
        assert_eq!(offered.label, "a · b");
        assert_eq!(offered.group, ToolGroup::Mcp);
    }

    #[test]
    fn labels_name_the_tool_the_site_or_the_provider() {
        assert_eq!(
            label_for(
                "mcp",
                &json!({"serverName":"github","originalToolName":"create_issue"})
            ),
            "github · create_issue"
        );
        assert_eq!(
            label_for(
                "read_mcp_resource",
                &json!({"serverName":"docs","uri":"file:///a"})
            ),
            "docs · file:///a"
        );
        assert_eq!(
            label_for("web_fetch", &json!({"host":"example.com"})),
            "example.com"
        );
        assert_eq!(label_for("web_search", &json!({"provider":"Exa"})), "Exa");
        assert_eq!(
            label_for(
                "web_search",
                &json!({"provider":"Parallel","fallback":"Exa, Tavily"})
            ),
            "Parallel, Exa, Tavily"
        );
        assert_eq!(label_for("web_fetch", &json!({})), "unnamed");
        let long = label_for("web_fetch", &json!({"host":"é".repeat(600)}));
        assert_eq!(long.chars().count(), MAX_LABEL_CHARS);
    }
}
