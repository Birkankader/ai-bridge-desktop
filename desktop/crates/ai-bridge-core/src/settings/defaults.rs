//! The known app settings: key, default value and the comment written above it in `settings.js`.
//!
//! Ports `DEFAULT_SETTINGS` and `COMMENT_MAP` of `backend/src/core/features/settings.ts`
//! (lines 55-180), in the same order: the order is the order of the file we write.
//!
//! Scope policy (unchanged): every setting is overridable per project; global-only is allowed only
//! where project scope is structurally impossible (`CLAUDE_CONFIG_DIR`, `nodePath`) or on product
//! grounds (`dockLayout`).

use serde_json::{Map, Value};

/// Settings whose value is a program for AI Bridge to launch. They are honoured from the global
/// `~/.ai-bridge/settings.js` only: a project's `.ai-bridge/settings.json` can arrive with a cloned
/// repository, and in the plugin it could make an "Open file" or "Open terminal" click (or a chat)
/// start any executable. ARCHITECTURE.md section 5, rule 6 (decided 2026-10-27).
///
/// * The project file's copy of these keys is dropped when the file is read
///   ([`super::AppSettings::read_project`]), which is the one place the app reads it, so no
///   consumer - the CLI locator, `apps::open`, anything built on the merged settings - sees it.
/// * Saving one at project scope is refused ([`super::AppSettings::save_setting_to_scope`]).
/// * `harnessPaths` (where to run each ACP harness from: an executable, a folder, a source
///   checkout) is a program to launch as well, and is listed so the harness port (R3) reads it
///   from the merged settings without a project being able to choose what runs.
///
/// A later key of this kind belongs here.
pub const LAUNCH_KEYS: [&str; 6] = [
    "cliPath",
    "terminalApp",
    "terminalShell",
    "openFilesWith",
    "openFilesWithCustom",
    "harnessPaths",
];

/// Whether `key` names a program to launch, and so is global-only.
pub fn is_launch_key(key: &str) -> bool {
    LAUNCH_KEYS.contains(&key)
}

/// Global-only settings that are not programs: no project is involved in what they decide.
///
/// * `checkForUpdatesOnStart`: the automatic update check runs once at the start, before any project
///   is open, and is about the app and not about a chat. A project's copy is ignored like a launch
///   key's, so the Settings page shows the value that is in effect.
/// * `updateChannel`: which update feed the app reads. A cloned repository must not be able to move
///   the app onto another release track.
/// * `autoInstallUpdates`: whether the app installs an update and restarts by itself while nobody uses
///   it. A cloned repository must not be able to make the app restart, or keep it on an old version.
/// * `shortcuts`: the keys of the whole app, which are muscle memory and must not move with the
///   project that happens to be open, or be rebound by a cloned repository.
/// * `nativeSetupClosed`: the first-run setup was finished or skipped on this computer; a project
///   cannot bring it back or hide it.
/// * `keepAwake`, `keepScreenAwake`: whether this computer may sleep, and its screen turn off and
///   lock, which is the app's to decide and not a project's.
/// * `ledgerView`: which of the two interfaces the person works in. Every window follows it, and a
///   cloned repository must not be able to switch the person's interface.
/// * `autoTextLanguage`: the language of mail summaries, reply drafts and the notes the app learns. The inbox
///   belongs to no project, and a project's memory is kept outside its folder.
pub const APP_WIDE_KEYS: [&str; 9] = [
    "checkForUpdatesOnStart",
    "updateChannel",
    "autoInstallUpdates",
    "shortcuts",
    "nativeSetupClosed",
    "keepAwake",
    "keepScreenAwake",
    "ledgerView",
    "autoTextLanguage",
];

/// Whether `key` can only be set in the global settings: a program to launch ([`LAUNCH_KEYS`]) or
/// an app-wide switch ([`APP_WIDE_KEYS`]). The webview lists the same keys it offers a row for in
/// `GLOBAL_ONLY_SETTING_KEYS` (`utils/settingsScope.ts`); `terminalShell` is a file-only key with no
/// row yet, and `AppSettings::read_project` drops its project copy like any other launch key.
pub fn is_global_only_key(key: &str) -> bool {
    is_launch_key(key) || APP_WIDE_KEYS.contains(&key)
}

/// `(key, default as JSON text, comment)`. Every key has a comment: the settings file is written
/// with these, and a key without one would ship an undocumented entry into the user's file.
pub(crate) const KNOWN_SETTINGS: &[(&str, &str, &str)] = &[
    ("cliPath", "null", "Claude CLI executable path (null = auto-detect)"),
    ("nodePath", "null", "Node.js executable path. Not used by AI Bridge Desktop (it starts the CLI itself); kept so a settings file shared with an older version still reads"),
    ("theme", r#""system""#, "Color theme: system, light, dark, modern-technical, scene or custom."),
    ("customTheme", r##"{"background":"#202534","accent":"#a7a4ff"}"##, "Background and accent colors for the custom theme."),
    ("sceneTheme", r#"{"id":"neon-rain","motion":true}"#, "The live scene behind the window for the scene theme, and whether it moves."),
    ("fontSize", "12", "Font size (8~32)"),
    ("uiDensity", r#""compact""#, "Interface density: compact or comfortable (larger control targets)"),
    ("ledgerView", "false", "The Ledger view: a redesigned interface in which every line stands beside its record, and Alt shows the record underneath. false = the classic interface. Global only: a project file never switches it"),
    ("zoomLevel", "1", "UI zoom (0.5~3). Adjust with Ctrl/Cmd +/- and Ctrl/Cmd + wheel. Unlike font size, it also scales icons and spacing"),
    ("lineHeight", "1.6", "Chat message line spacing (line-height multiplier, 0.5~10)"),
    ("autoScrollThreshold", "80", "Auto-scroll threshold (px). The view follows the stream only while within this distance of the end of the messages"),
    ("softWrap", "false", "Wrap long lines to the code block width (diffs, tool input/output, etc.). false = horizontal scroll"),
    ("messageNavigator", "true", "Show one dot per sent message at the start edge of the chat; clicking a dot scrolls to that message."),
    ("userMessageColor", "null", r##"Color of your own messages as "#RRGGBB". null follows the theme accent."##),
    ("messageNavigatorColor", "null", r##"Color of the message navigator dots as "#RRGGBB". null uses userMessageColor."##),
    ("terminalApp", "null", "Terminal program (null = OS default terminal)"),
    ("terminalShell", "null", "Program for the in-app terminal panel, as an absolute path (null = the platform's default shell: PowerShell on Windows, $SHELL elsewhere). Global only: a project file never chooses what runs"),
    ("openFilesWith", "null", r#"Program to open files with (null = OS default, "$custom" = use openFilesWithCustom)"#),
    ("openFilesWithCustom", "null", "Custom program to open files: { path, arguments } (%TARGET_PATH% in arguments is replaced with the file path)"),
    ("hostMode", r#""editor-tab""#, r#"Where the chat opens: "editor-tab" | "tool-window""#),
    ("openSettingsAs", r#""overlay""#, r#"How the settings screen opens: "overlay" | "new-tab""#),
    ("chatPagination", "true", "Load chat history page by page (older messages are added on scroll). false = load everything at once"),
    ("includeNestedSessions", "false", "Include sessions from subdirectories of the working directory in the session list. false = only the current directory"),
    ("uiLanguage", r#""turkish""#, r#"GUI display language: "turkish" or "english". null = Turkish. Independent of the agent's response language"#),
    ("autoTextLanguage", r#""turkish""#, r#"Language of what the app writes by itself, mail summaries, reply drafts and learned notes: "turkish" or "english". Independent of uiLanguage. Global only"#),
    ("useCtrlEnterToSend", "false", "true = send with Ctrl/Cmd+Enter and Enter inserts a newline. false = send with Enter"),
    ("enterWhileRunning", r#""queue""#, r#"What the send key does while a reply is running: "queue" adds the message to the queue, "steer" sends it now (the built-in agent ends its reply at the next step), "interrupt" stops the reply and sends it. Alt+Enter always stops and sends."#),
    ("focusInputOnEditorContext", "true", "true = after Alt+K inserts a file path, focus moves to the chat input"),
    ("lowResourceMode", "false", "Pause hidden chat rendering and offscreen message updates; running tasks continue."),
    ("checkForUpdatesOnStart", "true", "Check once, shortly after AI Bridge starts, whether a newer version exists, and offer it in a banner. Global only; has no effect in a build without an update feed."),
    ("autoInstallUpdates", "true", "Install an update by itself once AI Bridge has been idle for 15 minutes (no window used, no reply, background task, pull request review or terminal program running), restart, and open the windows where they were. While on, AI Bridge also checks for a newer version every 4 hours. false = nothing is installed until you choose to. Global only; has no effect in a build without an update feed."),
    ("updateChannel", r#""stable""#, "Which releases AI Bridge offers: stable, or beta for early versions as well. Beta releases carry the same signature. Global only; has no effect in a build without an update feed."),
    ("reasoningEffort", r#""auto""#, "Claude reasoning effort on the next message: auto, low, medium, high, xhigh or max. Auto follows provider settings."),
    ("harness", r#""native""#, r#"Agent runtime for new chats: native (AI Bridge's built-in runtime), claude (Claude Code CLI), opencode (OpenCode, run as "opencode acp"), deepseek (DeepSeek Harness, run as "dsh --profile acp") or codex (Codex, run as "codex-acp"). Existing chats keep the runtime they started on."#),
    ("shortcuts", "{}", r#"Keyboard shortcuts you rebound in Settings, e.g. { "new-chat": "Mod+Alt+N" }. Mod is Ctrl, or Cmd on a Mac. A shortcut not named here keeps its default. Read from this file only, never from a project."#),
    ("harnessPaths", "{}", r#"Where to run each harness from, e.g. { deepseek: "C:/src/deepseek-harness" }: an executable, an npm install folder, or a deepseek-harness source checkout (run like "pnpm dsh"). Unset = the copy AI Bridge installed, then PATH."#),
    ("keepAwake", r#""whileWorking""#, r#"When AI Bridge keeps this computer from going to sleep on its own: "whileWorking" while any agent's turn runs, "whileOpen" while the app is open (for scheduled messages and a paired phone), "off" never. The display may still turn off, unless keepScreenAwake is true. Read from this file only, never from a project."#),
    ("keepScreenAwake", "false", "true also keeps the display on and the screen from locking on its own while keepAwake keeps the computer awake. On Windows a pointer move of zero pixels follows half a minute without input, so to the system you look present. Locking it yourself still works. Read from this file only, never from a project. Off by default."),
    ("nativeSetupClosed", "false", "true once the first-run setup of the built-in agent was finished or skipped, so it is not offered again. Read from this file only, never from a project."),
    ("computerUse", "true", "Experimental. true lets the agent take screenshots and control the mouse and keyboard through a local MCP server. On by default."),
    ("mcpCodeMode", "false", "true gives a new built-in chat three tools to search and run MCP tools instead of every tool's schema in every request. A chat keeps what it started with. Read from this file only, never from a project. Off by default."),
    ("deferTools", "true", "true sends a built-in chat's rarely used tools (the screen, child tasks, the canvas, notes, memory, Jira, each MCP server...) only after the agent loads them with load_tools, so each request is smaller. A loaded group stays for the rest of the chat. Read from this file only, never from a project. On by default."),
    ("ponytailMode", r#""full""#, "The level of the Ponytail plugin's rules in every built-in chat's prompt: off, lite, full or ultra. Set on Ponytail's row under Settings > Plugins & hooks. Read from this file only, never from a project."),
    ("nativeChildConcurrency", "3", "How many child agents of one built-in chat's run work at the same time (1\u{2013}8); the rest wait in the queue. A run keeps the number it started with. The global task limit is for the turns of chats and does not bound children. Read from this file only, never from a project."),
    ("commandSandbox", "false", "Windows only. true runs the built-in agent's commands in an AppContainer: no network, read/write only in the workspace. false runs them with your own file and network access, as on Linux and macOS; each one still needs its approval unless the chat skips approvals. Off by default. Read from this file only, never from a project."),
    ("computerUseFullControl", "true", "true lets the built-in agent use computer use without an approval for each action. It acts as you, and a checkpoint cannot undo it. Read from this file only, never from a project. On by default."),
    ("computerUseLowEffort", "true", "true asks the model to think less while the built-in agent only works the screen: from the third request of such a run on, at low effort, until it does something else. false always keeps the effort of the model's settings. Read from this file only, never from a project. On by default."),
    ("fullAccessNetwork", "true", "true gives the network to the sandboxed commands the built-in agent runs without a card in Bypass permissions; false keeps them offline. Read from this file only, never from a project. On by default."),
    ("nativeReadDeny", "[]", r#"Files the built-in agent's file tools do not open, as .gitignore lines, e.g. [".env", "*.pem", "config/prod/*.json", "~/.ssh"]; a command can still read them. A name without / matches anywhere in a workspace folder. Read from this file only, never from a project."#),
    ("generateChatTitles", "true", "true lets the built-in agent name a new chat with one short request to its provider, after the first reply. false keeps the first words of the first message. Read from this file only, never from a project."),
    ("promptSuggestionEnabled", "true", "true lets the built-in agent suggest the message you may send next, with one short request to its provider after a turn ends: the composer shows it greyed out, Tab or the right arrow puts it in the box, and Enter sends it. Claude Code's own key. Not asked for a delegated task, in plan mode or while a goal works. Read from this file only, never from a project."),
    ("idleCompaction", "true", "true lets the built-in agent summarize a long chat you left alone for about an hour, before its provider's cache runs out, so the next message does not send the whole history again. Only a chat whose last request reached half of its working budget; the chat says it was summarized while you were away. Claude Code's own key. Not for a delegated task or while a goal works. Read from this file only, never from a project."),
    ("webTools", "false", "Experimental. true gives the agent web page and shader tools (open_page, page_layout, page_click, render_shader...) through a local MCP server. They run in a headless Chrome or Edge on this computer, drawing on the CPU. Off by default."),
    ("textOnlyModels", "[]", r#"Models that do not read images, e.g. ["my-model"]. * matches anything ("my-*", or "*" for every model). Images sent to these models, and computer-use screenshots, go as a text description (OCR text, layout, colors) instead of the image."#),
    ("chatCompletionsImageModels", "[]", r#"Models whose gateway (ANTHROPIC_BASE_URL) reads images only on its OpenAI-compatible /v1/chat/completions, e.g. ["my-model"]. * matches anything. A request to these models that carries an image goes there, translated both ways by a local proxy; every other request goes to /v1/messages unchanged."#),
    ("taskTemplates", "[]", "Saved project task templates: prompt, model, effort and explicit file references (maximum 50)."),
    ("contextWarningTokens", "32000", "Approximate context warning threshold in tokens (1000\u{2013}1000000)."),
    ("attachEditorContext", "true", "Whether the editor context chip starts active in a new session. false = the chip shows but starts inactive (clicks during a session are not saved)"),
    ("autoOpenDiffOnPermission", "true", "Whether to open the diff automatically when asking permission for a file edit. false = only the approval panel shows, and the diff opens when the file name in the prompt is clicked (the changes are kept either way, so they can be viewed later)"),
    ("diffSurface", r#""ide""#, r#"Where to draw the changes when asking permission for a file edit: "ide" (the IDE diff viewer) | "built-in" (our diff page). Always "built-in" when running without an IDE"#),
    ("browserDiffPresentation", r#""new-tab""#, r#"How our diff page opens in the browser: "new-tab" (a new browser tab) | "overlay" (a modal over the current session). In the IDE it opens as an editor tab, regardless of this value"#),
    ("syncModelToDefault", "true", "Changing the model (dropdown or cycle shortcut) also updates the CLI default model (the native model setting), not just the current session. true matches how the CLI behaves"),
    ("dockLayout", r#"{"order":[],"visible":["terminal","files"]}"#, "Top bar right dock layout: { order, visible }. order is the order of every item in the More menu, visible is the set of item ids shown in the dock. Both empty = not set (all hidden); a clean install shows the terminal and file panels"),
    ("env", "{}", "CLAUDE_CONFIG_DIR only. Other environment variables go in env of the native settings.json"),
    // Legacy keys kept ONLY so the migration can clear them: they moved to the native file
    // (language, respectGitignore, ultracode) or were replaced by diffSurface (showDiffInIde).
    ("language", "null", "[Legacy] Moved to the native settings.json. Kept only so migration can clear it"),
    ("respectGitignoreForContext", "false", "[Legacy] Moved to the native respectGitignore. Kept only so migration can clear it"),
    ("ultracode", "null", "[Legacy] Moved to the native settings.json (an official key the CLI reads). Kept only so migration can clear it"),
    ("showDiffInIde", "null", "[Legacy] Replaced by diffSurface. Kept only so migration can move the value and clear it"),
];

/// `DEFAULT_SETTINGS`, in file order. The models of the organization the build is made for
/// ([`crate::organization`]) take the place of the empty list in the table.
pub fn default_settings() -> Map<String, Value> {
    KNOWN_SETTINGS
        .iter()
        .map(|(key, default, _)| {
            let value = if *key == "chatCompletionsImageModels" {
                Value::from(crate::organization::chat_completions_image_models())
            } else {
                serde_json::from_str(default)
                    .unwrap_or_else(|e| panic!("default of {key} is not JSON: {e}"))
            };
            ((*key).to_owned(), value)
        })
        .collect()
}

/// Whether `key` is a setting this build knows (`key in DEFAULT_SETTINGS`).
pub fn is_known_key(key: &str) -> bool {
    KNOWN_SETTINGS.iter().any(|(known, _, _)| *known == key)
}

pub(crate) fn comment_for(key: &str) -> Option<&'static str> {
    KNOWN_SETTINGS
        .iter()
        .find(|(known, _, _)| *known == key)
        .map(|(_, _, comment)| *comment)
        .filter(|comment| !comment.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_default_parses_and_every_key_is_documented() {
        let defaults = default_settings();
        assert_eq!(defaults.len(), KNOWN_SETTINGS.len());
        for (key, _, comment) in KNOWN_SETTINGS {
            assert!(!comment.is_empty(), "{key} has no comment");
        }
        // A new install: small text, a Turkish interface, the compact density.
        assert_eq!(defaults["fontSize"], json!(12));
        assert_eq!(defaults["uiLanguage"], json!("turkish"));
        assert_eq!(defaults["autoTextLanguage"], json!("turkish"));
        assert!(is_global_only_key("autoTextLanguage"));
        assert_eq!(defaults["uiDensity"], json!("compact"));
        // The classic interface until the person turns the Ledger view on, and only they can.
        assert_eq!(defaults["ledgerView"], json!(false));
        assert!(is_global_only_key("ledgerView"));
        assert_eq!(defaults["lineHeight"], json!(1.6));
        // A clean install starts on the product's built-in agent, with the
        // low-resource mode off: the defaults of feature 064.
        assert_eq!(defaults["harness"], json!("native"));
        assert_eq!(defaults["lowResourceMode"], json!(false));
        // The agent's own switches: commands outside the sandbox, computer use on and handed over.
        assert_eq!(defaults["commandSandbox"], json!(false));
        assert_eq!(defaults["computerUse"], json!(true));
        assert_eq!(defaults["computerUseFullControl"], json!(true));
        assert_eq!(defaults["computerUseLowEffort"], json!(true));
        assert_eq!(defaults["chatPagination"], json!(true));
        assert_eq!(defaults["generateChatTitles"], json!(true));
        assert_eq!(defaults["promptSuggestionEnabled"], json!(true));
        assert_eq!(defaults["idleCompaction"], json!(true));
        // Always on, so no longer settings.
        assert!(!is_known_key("autoResumeOnLimit"));
        assert!(!is_known_key("offerNewChat"));
        assert_eq!(
            defaults["dockLayout"],
            json!({ "order": [], "visible": ["terminal", "files"] })
        );
        assert_eq!(
            defaults["chatCompletionsImageModels"],
            json!(["Acme-Large", "Acme-Small"])
        );
    }

    // The desktop app starts the CLI itself and has no use for a Node path; the key stays in the
    // template (and readable) for a settings file an older version shares, and says so.
    #[test]
    fn the_template_says_the_node_path_is_not_used_and_keeps_the_key() {
        let (_, default, comment) = KNOWN_SETTINGS
            .iter()
            .find(|(key, _, _)| *key == "nodePath")
            .expect("the key stays");
        assert_eq!(*default, "null");
        assert!(
            comment.contains("Not used by AI Bridge Desktop"),
            "{comment}"
        );
        assert!(!comment.contains("restart required"), "{comment}");
        assert!(default_settings().contains_key("nodePath"));
        let file = crate::settings::app::generate_settings_content(&default_settings());
        assert!(file.contains("nodePath: null"), "{file}");
        assert!(file.contains("Not used by AI Bridge Desktop"));
    }

    #[test]
    fn keys_are_unique_and_in_the_order_of_the_node_defaults() {
        let keys: Vec<&str> = KNOWN_SETTINGS.iter().map(|(k, _, _)| *k).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "duplicate key");
        assert_eq!(keys.first(), Some(&"cliPath"));
        assert_eq!(keys.last(), Some(&"showDiffInIde"));
    }

    /// Port of `settings.keyParity.test.ts`: every key the WebView can write is one the app
    /// accepts, otherwise saving fails with "Unknown settings key" and the control never persists.
    #[test]
    fn accepts_every_key_the_webview_can_send() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let source = std::fs::read_to_string(root.join("webview/src/types/settings.ts"))
            .expect("webview/src/types/settings.ts");
        let start = source
            .find("export enum SettingKey {")
            .expect("SettingKey enum in webview settings.ts");
        let block = &source[start..];
        let block = &block[..block.find("\n}").expect("end of SettingKey enum")];
        // `NAME = 'wire key',` lines only; comment lines may contain an `=` too.
        let keys: Vec<&str> = block
            .lines()
            .filter_map(|line| {
                let (name, rest) = line.split_once('=')?;
                let name = name.trim();
                if name.is_empty()
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                {
                    return None;
                }
                let rest = rest.trim().strip_prefix(['\'', '"'])?;
                rest.split(['\'', '"']).next()
            })
            .filter(|key| !key.is_empty())
            .collect();
        assert!(!keys.is_empty(), "parsed zero SettingKey members");
        let missing: Vec<&&str> = keys.iter().filter(|k| !is_known_key(k)).collect();
        assert!(
            missing.is_empty(),
            "SettingKey values missing from the app's known settings, so saving them fails with \
             \"Unknown settings key\": {missing:?}"
        );
    }
}
