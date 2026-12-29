//! The message handlers ported from `backend/src/core/handlers`.
//!
//! R0 covers what the app needs to open on the project selector with real data: the connection
//! lifecycle (`CLIENT_INFO`, `CLIENT_ERROR`, `PANEL_FOCUSED`), settings (app and Claude, including
//! the Claude config directory), the project list with its pins and aliases, About's version
//! info, and the thin handlers that call the [`crate::Host`]. Every other type falls to the router's
//! unknown-type path until its milestone ports it.

mod aib_command;
mod app_update;
mod atlassian;
mod atlassian_explanation_prompts;
mod atlassian_explanations;
mod atlassian_review_local;
mod atlassian_review_reading;
mod atlassian_review_said;
mod atlassian_review_team;
mod atlassian_reviews;
mod atlassian_work;
mod background;
mod bug_report;
mod canvas_notes;
mod change_explanations;
mod changelog;
mod chat;
mod cli_config;
mod cli_update;
mod client;
mod connection;
mod conversation;
mod explanation_writing;
mod files;
mod git;
mod git_history;
mod git_summary;
mod harness;
mod host_actions;
mod logging;
mod mail;
mod mcp;
mod native;
mod office;
mod office_chat;
mod pastes;
mod preview;
mod projects;
mod remote;
mod restart;
mod review;
mod rewind;
mod scheduled;
mod sessions;
mod settings;
mod start_with_system;
mod tasks;
mod terminal;
mod version;
mod voice_control;
mod window;
mod workspaces;

use crate::protocol::MessageType;
use crate::router::{Ctx, Router};
use serde_json::{Map, Value};

pub use atlassian_review_local::{review_local, LocalReview};
pub(crate) use atlassian_reviews::watch_pull_requests;
pub(crate) use changelog::watch_changelogs;
pub(crate) use mail::watch_mail;
pub(crate) use scheduled::scheduled_sender;

/// Register every handler this build has. Mirrors the `switch` of `handlers/index.ts`.
pub fn register_all(router: &mut Router) {
    // A due scheduled message is sent by the core, through the send a window makes. Wired here and
    // not when the services are built: the sender holds them (weakly), and a test may still swap a
    // part of the services before any router exists.
    {
        let services = std::sync::Arc::clone(router.services());
        services.scheduled.set_sender(scheduled_sender(&services));
    }
    router
        .register(MessageType::GET_NATIVE_TASKS, native::get_native_tasks)
        .register(MessageType::CHECK_NATIVE_TASK_PLAN, native::check_task_plan)
        .register(MessageType::GET_NATIVE_PROCESSES, native::get_processes)
        .register(MessageType::STOP_NATIVE_PROCESS, native::stop_process)
        .register(
            MessageType::READ_NATIVE_PROCESS_OUTPUT,
            native::read_process_output,
        )
        .register(MessageType::GET_NATIVE_TASK, native::get_native_task)
        .register(MessageType::FORK_NATIVE_SESSION, native::fork_session)
        .register(MessageType::EXPORT_NATIVE_CHAT, native::export_chat)
        .register(MessageType::IMPORT_NATIVE_CHAT, native::import_chat)
        .register(MessageType::GET_NATIVE_IMAGE, native::get_image)
        .register(
            MessageType::GET_NATIVE_TASK_CHANGES,
            native::get_native_task_changes,
        )
        .register(
            MessageType::GET_NATIVE_TASK_CHANGE_FILE,
            native::get_native_task_change_file,
        )
        .register(
            MessageType::OPEN_NATIVE_TASK_FOLDER,
            native::open_native_task_folder,
        )
        .register(MessageType::GET_NATIVE_RETENTION, native::get_retention)
        .register(
            MessageType::DELETE_NATIVE_RETENTION,
            native::delete_retention,
        )
        .register(MessageType::CANCEL_NATIVE_TASK, native::cancel_native_task)
        .register(MessageType::STEER_NATIVE_TASK, native::steer_native_task)
        .register(
            MessageType::CANCEL_NATIVE_TASK_STEER,
            native::cancel_native_task_steer,
        )
        .register(
            MessageType::ANSWER_NATIVE_TASK_PERMISSION,
            native::answer_native_task_permission,
        )
        .register(MessageType::GET_NATIVE_MCP_SERVERS, native::get_mcp)
        .register(
            MessageType::GET_NATIVE_PERMISSION_RULES,
            native::get_permission_rules,
        )
        .register(
            MessageType::DELETE_NATIVE_PERMISSION_RULE,
            native::delete_permission_rule,
        )
        .register(
            MessageType::CREATE_NATIVE_PERMISSION_DENY_RULE,
            native::create_permission_deny_rule,
        )
        .register(
            MessageType::GET_NATIVE_TOOL_APPROVALS,
            native::get_tool_approvals,
        )
        .register(
            MessageType::UPDATE_NATIVE_TOOL_APPROVAL_MODE,
            native::update_tool_approval_mode,
        )
        .register(
            MessageType::DELETE_NATIVE_TOOL_GRANT,
            native::delete_tool_grant,
        )
        .register(MessageType::GET_NATIVE_CHAT_GRANTS, native::get_chat_grants)
        .register(
            MessageType::CLEAR_NATIVE_CHAT_GRANTS,
            native::clear_chat_grants,
        )
        .register(MessageType::GET_NATIVE_MCP_PROMPTS, native::get_prompts)
        .register(MessageType::GET_NATIVE_MCP_PROMPT, native::get_prompt)
        .register(
            MessageType::AUTHENTICATE_NATIVE_MCP_SERVER,
            native::authenticate_mcp,
        )
        .register(
            MessageType::CANCEL_NATIVE_MCP_AUTHENTICATION,
            native::cancel_mcp_auth,
        )
        .register(MessageType::CREATE_NATIVE_MCP_SERVER, native::create_mcp)
        .register(MessageType::UPDATE_NATIVE_MCP_SERVER, native::update_mcp)
        .register(MessageType::DELETE_NATIVE_MCP_SERVER, native::delete_mcp)
        .register(
            MessageType::SET_NATIVE_MCP_SERVER_ENABLED,
            native::enable_mcp,
        )
        .register(
            MessageType::DISCOVER_NATIVE_MCP_SERVER,
            native::discover_mcp,
        )
        .register(MessageType::CANCEL_NATIVE_MCP_DISCOVERY, native::cancel_mcp)
        .register(MessageType::GET_NATIVE_TURNS, native::get_turns)
        .register(MessageType::GET_NATIVE_TURN_TRACE, native::get_turn_trace)
        .register(
            MessageType::GET_NATIVE_TURN_RECORDS,
            native::get_turn_records,
        )
        .register(MessageType::GET_NATIVE_COMPACTION, native::get_compaction)
        .register(
            MessageType::PREVIEW_NATIVE_COMPACTION,
            native::preview_compaction,
        )
        .register(MessageType::COMPACT_NATIVE_CONTEXT, native::compact_context)
        .register(
            MessageType::CANCEL_NATIVE_COMPACTION,
            native::cancel_compaction,
        )
        .register(MessageType::GET_NATIVE_PROVIDER, native::get)
        .register(MessageType::GET_ENGINE_CAPABILITIES, native::capabilities)
        .register(MessageType::UPDATE_NATIVE_PROVIDER, native::update)
        .register(MessageType::TEST_NATIVE_PROVIDER, native::test)
        .register(MessageType::CREATE_NATIVE_PROFILE, native::create_profile)
        .register(MessageType::DELETE_NATIVE_PROFILE, native::delete_profile)
        .register(MessageType::GET_NATIVE_MODELS, native::get_models)
        .register(MessageType::TRANSCRIBE_AUDIO, native::transcribe)
        .register(MessageType::GET_CODE_INDEXES, native::get_code_indexes)
        .register(
            MessageType::DELETE_CODE_INDEXES,
            native::delete_code_indexes,
        )
        .register(MessageType::SET_NATIVE_MODEL, native::set_chat_model)
        .register(MessageType::GET_NATIVE_COMMANDS, native::get_commands)
        .register(
            MessageType::OPEN_NATIVE_COMMANDS_FOLDER,
            native::open_commands_folder,
        )
        .register(MessageType::GET_NATIVE_AGENTS, native::get_agents)
        .register(
            MessageType::SET_NATIVE_AGENT_ENABLED,
            native::set_agent_enabled,
        )
        .register(MessageType::GET_NATIVE_AGENT, native::get_agent)
        .register(MessageType::CREATE_NATIVE_AGENT, native::create_agent)
        .register(MessageType::UPDATE_NATIVE_AGENT, native::update_agent)
        .register(MessageType::DELETE_NATIVE_AGENT, native::delete_agent)
        .register(MessageType::IMPORT_NATIVE_AGENT, native::import_agent)
        .register(MessageType::GET_NATIVE_TOOLS, native::get_tools)
        .register(MessageType::IMPROVE_MESSAGE, native::improve_message)
        .register(MessageType::SUMMARIZE_CHAT, native::summarize_chat)
        .register(
            MessageType::WRITE_NATIVE_AGENT_DRAFT,
            native::write_agent_draft,
        )
        .register(
            MessageType::WRITE_NATIVE_SKILL_DRAFT,
            native::write_skill_draft,
        )
        .register(MessageType::GET_NATIVE_SKILLS, native::get_skills)
        .register(
            MessageType::SET_NATIVE_SKILL_ENABLED,
            native::set_skill_enabled,
        )
        .register(MessageType::GET_NATIVE_SKILL, native::get_skill)
        .register(MessageType::CREATE_NATIVE_SKILL, native::create_skill)
        .register(MessageType::UPDATE_NATIVE_SKILL, native::update_skill)
        .register(MessageType::DELETE_NATIVE_SKILL, native::delete_skill)
        .register(MessageType::IMPORT_NATIVE_SKILL, native::import_skill)
        .register(MessageType::GET_NATIVE_SKILL_FILE, native::get_skill_file)
        .register(
            MessageType::UPDATE_NATIVE_SKILL_FILE,
            native::update_skill_file,
        )
        .register(
            MessageType::DELETE_NATIVE_SKILL_FILE,
            native::delete_skill_file,
        )
        .register(MessageType::ADD_NATIVE_SKILL_FILES, native::add_skill_files)
        .register(MessageType::GET_NATIVE_HOOKS, native::get_hooks)
        .register(MessageType::ADD_NATIVE_HOOK, native::add_hook)
        .register(MessageType::DELETE_NATIVE_HOOK, native::delete_hook)
        .register(MessageType::ENABLE_NATIVE_HOOKS, native::enable_hooks)
        .register(
            MessageType::SET_NATIVE_APP_HOOK_ENABLED,
            native::set_app_hook_enabled,
        )
        .register(
            MessageType::OPEN_NATIVE_HOOKS_FOLDER,
            native::open_hooks_folder,
        )
        .register(MessageType::GET_NATIVE_PLUGINS, native::get_plugins)
        .register(MessageType::INSTALL_NATIVE_PLUGIN, native::install_plugin)
        .register(
            MessageType::SET_NATIVE_PLUGIN_ENABLED,
            native::set_plugin_enabled,
        )
        .register(
            MessageType::ENABLE_NATIVE_PLUGIN_HOOKS,
            native::enable_plugin_hooks,
        )
        .register(MessageType::DELETE_NATIVE_PLUGIN, native::delete_plugin)
        .register(MessageType::CHECK_NATIVE_PLUGINS, native::check_plugins)
        .register(
            MessageType::REINSTALL_NATIVE_PLUGIN,
            native::reinstall_plugin,
        )
        .register(MessageType::SET_NATIVE_PLUGIN_KEY, native::set_plugin_key)
        .register(
            MessageType::OPEN_NATIVE_PLUGINS_FOLDER,
            native::open_plugins_folder,
        )
        .register(
            MessageType::SIGN_IN_NATIVE_PROVIDER,
            native::sign_in_provider,
        )
        .register(
            MessageType::CANCEL_NATIVE_PROVIDER_SIGN_IN,
            native::cancel_provider_sign_in,
        )
        .register(
            MessageType::SIGN_OUT_NATIVE_PROVIDER,
            native::sign_out_provider,
        )
        .register(MessageType::GET_NATIVE_USAGE, native::get_usage)
        .register(MessageType::GET_NATIVE_MONITOR, native::get_monitor)
        .register(MessageType::OPEN_PREVIEW, preview::open_preview)
        .register(MessageType::CLOSE_PREVIEW, preview::close_preview)
        .register(
            MessageType::SET_PREVIEW_PICKING,
            preview::set_preview_picking,
        )
        .register(MessageType::SET_PREVIEW_BOUNDS, preview::set_preview_bounds)
        .register(MessageType::GET_PREVIEW_STATE, preview::get_preview_state)
        .register(
            MessageType::GET_NATIVE_SYSTEM_PROMPT,
            native::get_system_prompt,
        )
        .register(
            MessageType::UPDATE_NATIVE_SYSTEM_PROMPT,
            native::update_system_prompt,
        )
        .register(
            MessageType::DELETE_NATIVE_SYSTEM_PROMPT,
            native::delete_system_prompt,
        )
        .register(MessageType::GET_NATIVE_FORMATTER, native::get_formatter)
        .register(
            MessageType::UPDATE_NATIVE_FORMATTER,
            native::update_formatter,
        )
        .register(
            MessageType::GET_NATIVE_TEAM_TEMPLATES,
            native::get_team_templates,
        )
        .register(
            MessageType::CREATE_NATIVE_TEAM_TEMPLATE,
            native::create_team_template,
        )
        .register(
            MessageType::UPDATE_NATIVE_TEAM_TEMPLATE,
            native::update_team_template,
        )
        .register(
            MessageType::DELETE_NATIVE_TEAM_TEMPLATE,
            native::delete_team_template,
        )
        .register(MessageType::GET_NATIVE_MEMORY, native::get_memory)
        .register(MessageType::UPDATE_NATIVE_MEMORY, native::update_memory)
        .register(
            MessageType::CREATE_NATIVE_MEMORY_ENTRY,
            native::create_memory_entry,
        )
        .register(
            MessageType::UPDATE_NATIVE_MEMORY_ENTRY,
            native::update_memory_entry,
        )
        .register(
            MessageType::DELETE_NATIVE_MEMORY_ENTRY,
            native::delete_memory_entry,
        )
        .register(
            MessageType::UNDO_NATIVE_MEMORY_ENTRY,
            native::undo_memory_entry,
        )
        .register(
            MessageType::UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL,
            native::update_memory_entry_helpful,
        )
        .register(
            MessageType::DELETE_NATIVE_MEMORY_ARCHIVE,
            native::delete_memory_archive,
        )
        .register(
            MessageType::RESOLVE_NATIVE_MEMORY_PENDING,
            native::resolve_memory_pending,
        )
        .register(MessageType::GET_NATIVE_WEB_SEARCH, native::get_web_search)
        .register(
            MessageType::UPDATE_NATIVE_WEB_SEARCH,
            native::update_web_search,
        )
        .register(
            MessageType::SET_NATIVE_WEB_SEARCH_KEY,
            native::set_web_search_key,
        )
        .register(MessageType::TEST_NATIVE_WEB_SEARCH, native::test_web_search)
        .register(
            MessageType::GET_ATLASSIAN_CONNECTIONS,
            atlassian::get_connections,
        )
        .register(
            MessageType::UPDATE_ATLASSIAN_CONNECTION,
            atlassian::update_connection,
        )
        .register(MessageType::SET_ATLASSIAN_TOKEN, atlassian::set_token)
        .register(
            MessageType::TEST_ATLASSIAN_CONNECTION,
            atlassian::test_connection,
        )
        .register(
            MessageType::GET_BITBUCKET_REPOSITORY,
            atlassian::get_repository,
        )
        .register(
            MessageType::START_JIRA_ISSUE_WORK,
            atlassian_work::start_issue_work,
        )
        .register(
            MessageType::WRITE_JIRA_ISSUE_PROMPT,
            atlassian_work::write_issue_prompt,
        )
        .register(
            MessageType::FORGET_JIRA_ISSUE_WORK,
            atlassian_work::forget_issue_work,
        )
        .register(MessageType::GET_JIRA_WORKLOGS, atlassian_work::get_worklogs)
        .register(
            MessageType::GET_JIRA_WORKLOG_DRAFTS,
            atlassian_work::get_worklog_drafts,
        )
        .register(
            MessageType::CREATE_JIRA_WORKLOG,
            atlassian_work::create_worklog,
        )
        .register(
            MessageType::DELETE_JIRA_WORKLOG_DRAFT,
            atlassian_work::delete_worklog_draft,
        )
        .register(
            MessageType::GET_BITBUCKET_PULL_REQUEST_DRAFT,
            atlassian_work::get_pull_request_draft,
        )
        .register(
            MessageType::WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION,
            atlassian_work::write_pull_request_description,
        )
        .register(
            MessageType::CREATE_BITBUCKET_PULL_REQUEST,
            atlassian_work::create_pull_request,
        )
        .register(MessageType::GET_BITBUCKET_USERS, atlassian_work::get_users)
        .register(
            MessageType::GET_BITBUCKET_BRANCH_PULL_REQUESTS,
            atlassian_work::get_branch_pull_requests,
        )
        .register(
            MessageType::GET_BITBUCKET_PULL_REQUESTS,
            atlassian_work::get_pull_requests,
        )
        .register(
            MessageType::GET_BITBUCKET_PULL_REQUEST,
            atlassian_work::get_pull_request,
        )
        .register(
            MessageType::GET_BITBUCKET_PULL_REQUEST_ACTIVITIES,
            atlassian_work::get_pull_request_activities,
        )
        .register(
            MessageType::CREATE_BITBUCKET_PULL_REQUEST_COMMENT,
            atlassian_work::create_pull_request_comment,
        )
        .register(
            MessageType::SET_BITBUCKET_PULL_REQUEST_STATUS,
            atlassian_work::set_pull_request_status,
        )
        .register(
            MessageType::MERGE_BITBUCKET_PULL_REQUEST,
            atlassian_work::merge_pull_request,
        )
        .register(
            MessageType::SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH,
            atlassian_work::switch_to_pull_request_branch,
        )
        .register(
            MessageType::EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS,
            atlassian_work::export_pull_request_comments,
        )
        .register(
            MessageType::REVIEW_BITBUCKET_PULL_REQUEST,
            atlassian_reviews::review_pull_request,
        )
        .register(
            MessageType::GET_BITBUCKET_REVIEWS,
            atlassian_reviews::get_reviews,
        )
        .register(
            MessageType::QUEUE_BITBUCKET_REVIEWS,
            atlassian_reviews::queue_reviews,
        )
        .register(
            MessageType::DELETE_BITBUCKET_REVIEW_DRAFTS,
            atlassian_reviews::delete_review_drafts,
        )
        .register(
            MessageType::CHECK_BITBUCKET_REVIEW_DRAFTS,
            atlassian_reviews::check_review_drafts,
        )
        .register(
            MessageType::SET_BITBUCKET_AUTO_REVIEW,
            atlassian_reviews::set_auto_review,
        )
        .register(MessageType::GET_CHANGELOG, changelog::get_changelog)
        .register(
            MessageType::UPDATE_CHANGELOG_SETTINGS,
            changelog::update_settings,
        )
        .register(
            MessageType::UPDATE_CHANGELOG_ENTRIES,
            changelog::update_entries,
        )
        .register(
            MessageType::WRITE_CHANGELOG_ENTRIES,
            changelog::write_entries,
        )
        .register(MessageType::REVISE_CHANGELOG_ENTRY, changelog::revise_entry)
        .register(MessageType::SEND_CHANGELOG, changelog::send_changelog)
        .register(
            MessageType::EXPLAIN_BITBUCKET_PULL_REQUEST,
            atlassian_explanations::explain_pull_request,
        )
        .register(
            MessageType::STOP_BITBUCKET_EXPLANATION,
            atlassian_explanations::stop_explanation,
        )
        .register(
            MessageType::GET_BITBUCKET_EXPLANATION,
            atlassian_explanations::get_explanation,
        )
        .register(
            MessageType::GET_BITBUCKET_EXPLANATIONS,
            atlassian_explanations::get_explanations,
        )
        .register(
            MessageType::DELETE_BITBUCKET_EXPLANATION,
            atlassian_explanations::delete_explanation,
        )
        .register(
            MessageType::ASK_BITBUCKET_EXPLANATION,
            atlassian_explanations::ask_explanation,
        )
        .register(
            MessageType::EXPORT_EXPLANATION,
            atlassian_explanations::export_explanation,
        )
        .register(
            MessageType::UPDATE_JIRA_BOARD_VIEW,
            atlassian::update_board_view,
        )
        .register(MessageType::CREATE_JIRA_QUERY, atlassian::create_query)
        .register(MessageType::DELETE_JIRA_QUERY, atlassian::delete_query)
        .register(MessageType::GET_JIRA_ISSUES, atlassian::get_issues)
        .register(MessageType::GET_JIRA_ISSUE, atlassian::get_issue)
        .register(
            MessageType::GET_JIRA_TRANSITIONS,
            atlassian::get_transitions,
        )
        .register(
            MessageType::TRANSITION_JIRA_ISSUE,
            atlassian::transition_issue,
        )
        .register(MessageType::GET_JIRA_BOARDS, atlassian::get_boards)
        .register(
            MessageType::GET_JIRA_BOARD_CONFIGURATION,
            atlassian::get_board_configuration,
        )
        .register(MessageType::MOVE_NATIVE_CREDENTIAL, native::move_credential)
        .register(MessageType::GET_NATIVE_CHECKPOINTS, native::get_checkpoints)
        .register(
            MessageType::PREVIEW_NATIVE_CHECKPOINT,
            native::preview_checkpoint,
        )
        .register(
            MessageType::RESTORE_NATIVE_CHECKPOINT,
            native::restore_checkpoint,
        )
        .register(
            MessageType::WITHDRAW_STOPPED_MESSAGE,
            native::withdraw_stopped_message,
        )
        .register(
            MessageType::CANCEL_NATIVE_CHECKPOINT_RESTORE,
            native::cancel_checkpoint,
        )
        .register(
            MessageType::RESOLVE_NATIVE_CHECKPOINT_RESTORE,
            native::resolve_checkpoint,
        )
        .register(
            MessageType::PREVIEW_NATIVE_TASK_APPLY,
            native::preview_task_apply,
        )
        .register(
            MessageType::APPLY_NATIVE_TASK_RESULT,
            native::apply_task_result,
        )
        .register(
            MessageType::PREVIEW_NATIVE_EDIT_REVERT,
            native::preview_edit_revert,
        )
        .register(MessageType::REVERT_NATIVE_EDIT, native::revert_edit)
        // MCP servers
        .register(MessageType::GET_MCP_SERVERS, mcp::get_mcp_servers)
        .register(MessageType::RECONNECT_MCP_SERVER, mcp::reconnect_mcp_server)
        .register(
            MessageType::AUTHENTICATE_MCP_SERVER,
            mcp::authenticate_mcp_server,
        )
        .register(
            MessageType::CANCEL_MCP_SERVER_AUTHENTICATION,
            mcp::cancel_mcp_server_authentication,
        )
        .register(
            MessageType::CLEAR_MCP_SERVER_AUTH,
            mcp::clear_mcp_server_auth,
        )
        .register(
            MessageType::SET_MCP_SERVER_ENABLED,
            mcp::set_mcp_server_enabled_handler,
        )
        .register(
            MessageType::SUBMIT_MCP_OAUTH_CALLBACK_URL,
            mcp::submit_mcp_oauth_callback_url,
        )
        .register(MessageType::ADD_MCP_SERVER, mcp::add_mcp_server_handler)
        .register(
            MessageType::REMOVE_MCP_SERVER,
            mcp::remove_mcp_server_handler,
        )
        .register(
            MessageType::SEARCH_MCP_REGISTRY,
            mcp::search_mcp_registry_handler,
        )
        .register(MessageType::GET_MCP_SERVER_TOOLS, mcp::get_mcp_server_tools)
        // connection lifecycle
        .register(MessageType::CLIENT_INFO, client::client_info)
        .register(MessageType::CLIENT_ERROR, client::client_error)
        .register(MessageType::LOG_BATCH, logging::log_batch)
        .register(MessageType::PANEL_FOCUSED, client::panel_focused)
        // settings
        .register(MessageType::GET_SETTINGS, settings::get_settings)
        .register(MessageType::SAVE_SETTINGS, settings::save_settings)
        .register(
            MessageType::GET_CLAUDE_SETTINGS,
            settings::get_claude_settings,
        )
        .register(
            MessageType::SAVE_CLAUDE_SETTINGS,
            settings::save_claude_settings,
        )
        .register(
            MessageType::GET_CLAUDE_CONFIG_DIR,
            settings::get_claude_config_dir,
        )
        .register(
            MessageType::SAVE_CLAUDE_CONFIG_DIR,
            settings::save_claude_config_dir,
        )
        // projects
        .register(
            MessageType::OPEN_CHAT_WITHOUT_FOLDER,
            projects::open_chat_without_folder,
        )
        .register(MessageType::GET_PROJECTS, projects::get_projects)
        .register(
            MessageType::SET_PROJECT_FAVORITE,
            projects::set_project_favorite,
        )
        .register(MessageType::SET_PROJECT_META, projects::set_project_meta)
        .register(
            MessageType::GET_PROJECT_COMMANDS,
            projects::get_project_commands,
        )
        .register(
            MessageType::ADD_PROJECT_COMMAND,
            projects::add_project_command,
        )
        .register(
            MessageType::DELETE_PROJECT_COMMAND,
            projects::delete_project_command,
        )
        .register(
            MessageType::PREVIEW_DELETE_PROJECT,
            projects::preview_delete_project,
        )
        .register(MessageType::DELETE_PROJECT, projects::delete_project)
        .register(MessageType::ADD_PROJECT, projects::add_project)
        .register(MessageType::HIDE_PROJECT, projects::hide_project)
        // chat: one CLI per session
        .register(MessageType::SEND_MESSAGE, chat::send_message)
        .register(MessageType::STOP_SESSION, chat::stop_session)
        .register(MessageType::PREWARM_SESSION, chat::prewarm_session)
        .register(MessageType::SET_MODEL, chat::set_model)
        .register(MessageType::SET_PERMISSION_MODE, chat::set_permission_mode)
        .register(
            MessageType::SEND_CONTROL_REQUEST,
            chat::send_control_request,
        )
        .register(MessageType::TOOL_RESPONSE, chat::tool_response)
        .register(MessageType::CREATE_SESSION, chat::create_session)
        .register(MessageType::RECLAIM_SESSION, chat::reclaim_session)
        // sessions and history
        .register(MessageType::GET_SESSIONS, sessions::get_sessions)
        .register(MessageType::LOAD_SESSION, sessions::load_session)
        .register(
            MessageType::GET_CHILD_SESSIONS,
            sessions::get_child_sessions,
        )
        .register(MessageType::UPDATE_NATIVE_GOAL, native::update_native_goal)
        .register(
            MessageType::GET_SESSION_PARENT,
            sessions::get_session_parent,
        )
        .register(MessageType::LOAD_OLDER_MESSAGES, sessions::load_session)
        .register(MessageType::GET_SESSION_PAGE, sessions::get_session_page)
        .register(
            MessageType::LOAD_PROMPT_HISTORY,
            sessions::load_prompt_history,
        )
        .register(MessageType::DELETE_SESSION, sessions::delete_session)
        .register(MessageType::RENAME_SESSION, sessions::rename_session)
        .register(MessageType::GET_SESSION_MARKS, sessions::get_session_marks)
        .register(
            MessageType::SET_SESSION_PINNED,
            sessions::set_session_pinned,
        )
        .register(
            MessageType::SET_SESSION_ARCHIVED,
            sessions::set_session_archived,
        )
        .register(MessageType::SET_SESSION_SEEN, sessions::set_session_seen)
        // the agent runtimes behind the ACP bridge: where each is, and installing one
        .register(MessageType::GET_HARNESS_STATUS, harness::get_harness_status)
        .register(MessageType::INSTALL_HARNESS, harness::install_harness)
        // the claude CLI
        .register(MessageType::GET_CLI_CONFIG, cli_config::get_cli_config)
        .register(
            MessageType::GET_DETECTED_CLI_PATH,
            cli_config::get_detected_cli_path,
        )
        // about
        .register(MessageType::GET_VERSION, version::get_version)
        .register(
            MessageType::GET_BUG_REPORT_TARGET,
            bug_report::get_bug_report_target,
        )
        .register(MessageType::SEND_BUG_REPORT, bug_report::send_bug_report)
        // updating the CLI, and whether the account can still select Fable
        .register(
            MessageType::GET_CLI_UPDATE_INFO,
            cli_update::get_cli_update_info,
        )
        .register(MessageType::UPDATE_CLI, cli_update::update_cli)
        .register(
            MessageType::PROBE_FABLE_AVAILABILITY,
            cli_update::probe_fable_availability,
        )
        // updating AI Bridge itself: ask the feed, and install after the user's click
        .register(MessageType::CHECK_FOR_UPDATE, app_update::check_for_update)
        .register(MessageType::INSTALL_UPDATE, app_update::install_update)
        .register(
            MessageType::REPORT_USER_ACTIVITY,
            app_update::report_user_activity,
        )
        // the Windows user environment and the connection test
        .register(
            MessageType::GET_WINDOWS_USER_ENV,
            connection::get_windows_user_env,
        )
        .register(
            MessageType::SAVE_WINDOWS_USER_ENV,
            connection::save_windows_user_env,
        )
        .register(MessageType::TEST_CONNECTION, connection::test_connection)
        // the task queue and the resource panel
        .register(
            MessageType::GET_RUNTIME_RESOURCES,
            tasks::get_runtime_resources,
        )
        .register(MessageType::GET_RUNTIME_TASKS, tasks::get_runtime_tasks)
        .register(
            MessageType::SET_TASK_CONCURRENCY,
            tasks::set_task_concurrency,
        )
        .register(MessageType::STEER_QUEUED_TASK, tasks::steer_queued_task)
        .register(
            MessageType::REORDER_QUEUED_TASKS,
            tasks::reorder_queued_tasks,
        )
        .register(MessageType::MERGE_QUEUED_TASKS, tasks::merge_queued_tasks)
        .register(MessageType::CANCEL_QUEUED_TASK, tasks::cancel_queued_task)
        .register(MessageType::STOP_RUNTIME_TASK, tasks::stop_runtime_task)
        .register(MessageType::UPDATE_QUEUED_TASK, tasks::update_queued_task)
        .register(
            MessageType::INTERRUPT_WITH_QUEUED_TASK,
            tasks::interrupt_with_queued_task,
        )
        .register(
            MessageType::DELETE_NATIVE_HELD_MESSAGE,
            tasks::delete_native_held_message,
        )
        // scheduled messages ("send later")
        .register(MessageType::SCHEDULE_MESSAGE, scheduled::schedule_message)
        .register(
            MessageType::CANCEL_SCHEDULED_MESSAGE,
            scheduled::cancel_scheduled_message,
        )
        .register(
            MessageType::UPDATE_SCHEDULED_MESSAGE,
            scheduled::update_scheduled_message,
        )
        .register(
            MessageType::GET_SCHEDULED_MESSAGES,
            scheduled::get_scheduled_messages,
        )
        .register(
            MessageType::GET_ALL_SCHEDULED_MESSAGES,
            scheduled::get_all_scheduled_messages,
        )
        .register(
            MessageType::RUN_SCHEDULED_MESSAGE,
            scheduled::run_scheduled_message,
        )
        // rewinding the files of a send, and branching a conversation at one
        .register(MessageType::REWIND_CODE, rewind::rewind_code)
        .register(MessageType::FORK_SESSION, rewind::fork_session)
        // conversation search, bookmarks and notes
        .register(
            MessageType::SEARCH_CONVERSATIONS,
            conversation::search_conversations,
        )
        .register(
            MessageType::CANCEL_CONVERSATION_SEARCH,
            conversation::cancel_conversation_search,
        )
        .register(
            MessageType::GET_CONVERSATION_ANNOTATIONS,
            conversation::get_conversation_annotations,
        )
        .register(
            MessageType::SAVE_CONVERSATION_ANNOTATION,
            conversation::save_conversation_annotation,
        )
        // the Canvas tab of a built-in chat and the Notes tab of a folder
        .register(MessageType::GET_CANVAS, canvas_notes::get_canvas)
        .register(MessageType::SAVE_CANVAS, canvas_notes::save_canvas)
        .register(
            MessageType::RESTORE_CANVAS_VERSION,
            canvas_notes::restore_canvas_version,
        )
        .register(MessageType::DELETE_CANVAS, canvas_notes::delete_canvas)
        .register(
            MessageType::OPEN_CANVAS_IN_BROWSER,
            canvas_notes::open_canvas_in_browser,
        )
        .register(MessageType::GET_NOTES, canvas_notes::get_notes)
        .register(MessageType::SAVE_NOTE, canvas_notes::save_note)
        .register(MessageType::DELETE_NOTE, canvas_notes::delete_note)
        // background tasks: agent transcripts and live output
        .register(
            MessageType::GET_AGENT_TRANSCRIPT,
            background::get_agent_transcript,
        )
        .register(
            MessageType::WATCH_BACKGROUND_TASK_OUTPUT,
            background::watch_background_task_output,
        )
        .register(
            MessageType::UNWATCH_BACKGROUND_TASK_OUTPUT,
            background::unwatch_background_task_output,
        )
        .register(
            MessageType::FIND_BG_TASK_OUTPUT_PATH,
            background::find_background_task_output_path_handler,
        )
        // host actions
        .register(MessageType::OPEN_URL, host_actions::open_url)
        .register(MessageType::OPEN_NEW_TAB, host_actions::open_new_tab)
        .register(MessageType::OPEN_SESSION, host_actions::open_session)
        .register(MessageType::OPEN_DIFF_TAB, host_actions::open_diff_tab)
        .register(MessageType::CLOSE_DIFF_TAB, host_actions::close_diff_tab)
        .register(
            MessageType::SHOW_NOTIFICATION,
            host_actions::show_notification,
        )
        .register(MessageType::RESTART_BACKEND, restart::restart_backend)
        .register(MessageType::OPEN_SETTINGS, host_actions::open_settings)
        .register(MessageType::OPEN_TERMINAL, host_actions::open_terminal)
        .register(MessageType::OPEN_DEV_TOOLS, host_actions::open_dev_tools)
        .register(MessageType::GET_WINDOW_CHROME, window::get_window_chrome)
        .register(MessageType::WINDOW_MINIMIZE, window::window_minimize)
        .register(
            MessageType::WINDOW_TOGGLE_MAXIMIZE,
            window::window_toggle_maximize,
        )
        .register(MessageType::WINDOW_CLOSE, window::window_close)
        .register(
            MessageType::WINDOW_START_DRAGGING,
            window::window_start_dragging,
        )
        .register(MessageType::WINDOW_READY, window::window_ready)
        .register(MessageType::SET_WINDOW_THEME, window::set_window_theme)
        .register(MessageType::SET_TASKBAR_STATE, window::set_taskbar_state)
        .register(MessageType::REVEAL_PATH, window::reveal_path)
        .register(
            MessageType::OPEN_FOLDER_DIALOG,
            host_actions::open_folder_dialog,
        )
        .register(MessageType::PICK_FILES, host_actions::pick_files)
        .register(MessageType::EXPORT_CHAT, host_actions::export_chat)
        .register(MessageType::SAVE_PASTED_TEXT, pastes::save_pasted_text)
        // the review of a proposed edit: preview, partial approval, base refresh
        .register(MessageType::OPEN_DIFF, review::open_diff)
        .register(MessageType::GET_DIFF_PREVIEW, review::get_diff_preview)
        .register(MessageType::RESOLVE_DIFF, review::resolve_diff)
        .register(
            MessageType::REFRESH_DIFF_PREVIEW,
            review::refresh_diff_preview,
        )
        // files, editors, terminals and sounds
        .register(MessageType::LIST_PROJECT_FILES, files::list_project_files)
        .register(
            MessageType::GET_FILE_SUGGESTION_TRUST,
            files::get_file_suggestion_trust,
        )
        .register(
            MessageType::UPDATE_FILE_SUGGESTION_TRUST,
            files::update_file_suggestion_trust,
        )
        .register(
            MessageType::LIST_PROJECT_DIRECTORY,
            files::list_project_directory,
        )
        .register(MessageType::READ_PROJECT_FILE, files::read_project_file)
        .register(
            MessageType::SEARCH_PROJECT_CONTENT,
            files::search_project_content,
        )
        .register(MessageType::OPEN_FILE, files::open_file)
        .register(
            MessageType::GET_AVAILABLE_EDITORS,
            files::get_available_editors,
        )
        .register(
            MessageType::GET_AVAILABLE_TERMINALS,
            files::get_available_terminals,
        )
        .register(MessageType::TERMINAL_OPEN, terminal::open)
        .register(MessageType::TERMINAL_WRITE, terminal::write)
        .register(MessageType::TERMINAL_RESIZE, terminal::resize)
        .register(MessageType::TERMINAL_CLOSE, terminal::close)
        .register(MessageType::LIST_SYSTEM_SOUNDS, files::list_system_sounds)
        .register(MessageType::PLAY_SYSTEM_SOUND, files::play_system_sound)
        // access from another device: managed from a window, refused from a paired device
        .register(MessageType::GET_REMOTE_ACCESS, remote::get_remote_access)
        .register(
            MessageType::UPDATE_REMOTE_ACCESS,
            remote::update_remote_access,
        )
        .register(
            MessageType::CREATE_REMOTE_PAIRING_CODE,
            remote::create_remote_pairing_code,
        )
        .register(
            MessageType::DELETE_REMOTE_DEVICE,
            remote::delete_remote_device,
        )
        // the office: who is at their desk, and the token leaderboard (docs/desktop/OFFICE.md)
        .register(MessageType::GET_OFFICE, office::get_office)
        .register(MessageType::UPDATE_OFFICE, office::update_office)
        .register(MessageType::BUY_OFFICE_ITEM, office::buy_office_item)
        .register(MessageType::EQUIP_OFFICE_ITEM, office::equip_office_item)
        .register(MessageType::UPDATE_OFFICE_LOOK, office::update_office_look)
        .register(MessageType::SEND_OFFICE_CHAT, office_chat::send_office_chat)
        .register(
            MessageType::WATCH_OFFICE_CHAT,
            office_chat::watch_office_chat,
        )
        .register(MessageType::GET_OFFICE_CHAT, office_chat::get_office_chat)
        .register(
            MessageType::ARRANGE_OFFICE_DESK,
            office::arrange_office_desk,
        )
        .register(
            MessageType::BUY_OFFICE_ROOM_ITEM,
            office::buy_office_room_item,
        )
        .register(
            MessageType::PLACE_OFFICE_ROOM_ITEM,
            office::place_office_room_item,
        )
        .register(MessageType::SEND_OFFICE_GIFT, office::send_office_gift)
        .register(MessageType::BUY_OFFICE_COIN, office::buy_office_coin)
        .register(MessageType::PLAY_OFFICE_SONG, office::play_office_song)
        .register(
            MessageType::START_OFFICE_FOOSBALL,
            office::start_office_foosball,
        )
        .register(
            MessageType::ACCEPT_OFFICE_FOOSBALL,
            office::accept_office_foosball,
        )
        .register(
            MessageType::LEAVE_OFFICE_FOOSBALL,
            office::leave_office_foosball,
        )
        .register(
            MessageType::EXCHANGE_OFFICE_FOOSBALL_FRAME,
            office::exchange_office_foosball_frame,
        )
        .register(
            MessageType::BUILD_OFFICE_SNOWMAN,
            office::build_office_snowman,
        )
        .register(MessageType::USE_OFFICE_BOARD, office::use_office_board)
        .register(MessageType::ROAM_IN_OFFICE, office::roam_in_office)
        .register(
            MessageType::SWITCH_OFFICE_ROOM_ITEM,
            office::switch_office_room_item,
        )
        .register(
            MessageType::INTERACT_IN_OFFICE,
            office_chat::interact_in_office,
        )
        // mail: the Outlook inbox summed up, and what waits for an answer
        .register(MessageType::GET_MAIL, mail::get_mail)
        .register(MessageType::UPDATE_MAIL, mail::update_mail)
        .register(MessageType::CHECK_MAIL, mail::check_mail)
        .register(MessageType::SET_MAIL_DONE, mail::set_mail_done)
        .register(MessageType::SET_MAIL_DRAFT, mail::set_mail_draft)
        .register(MessageType::SEND_MAIL_REPLY, mail::send_mail_reply)
        .register(MessageType::OPEN_MAIL, mail::open_mail)
        // the `aib` command: the built-in agent from a console, put on PATH from Settings
        .register(
            MessageType::GET_BROWSER_BRIDGE_SETUP,
            host_actions::get_browser_bridge_setup,
        )
        .register(
            MessageType::OPEN_BROWSER_BRIDGE_SETUP,
            host_actions::open_browser_bridge_setup,
        )
        // dictation anywhere on the computer: the words go to the focused program
        .register(
            MessageType::TYPE_DICTATED_TEXT,
            host_actions::type_dictated_text,
        )
        // voice control: the user talks and the app uses their computer
        .register(MessageType::OPEN_VOICE_CONTROL, voice_control::open)
        .register(MessageType::CLOSE_VOICE_CONTROL, voice_control::close)
        .register(MessageType::RESIZE_VOICE_CONTROL, voice_control::resize)
        .register(MessageType::FOCUS_VOICE_CONTROL, voice_control::focus)
        .register(MessageType::RESIZE_VOICE_CARD, voice_control::resize_card)
        .register(MessageType::START_VOICE_CONTROL, voice_control::start)
        .register(MessageType::SEND_VOICE_COMMAND, voice_control::command)
        .register(MessageType::SEND_VOICE_AUDIO, voice_control::audio)
        .register(MessageType::CONTROL_VOICE, voice_control::control)
        .register(MessageType::GET_VOICE_CONTROL, voice_control::get)
        .register(MessageType::SAVE_VOICE_CONTROL, voice_control::save)
        .register(
            MessageType::INSTALL_SPEECH_ENGINE,
            voice_control::install_speech,
        )
        .register(
            MessageType::REMOVE_SPEECH_ENGINE,
            voice_control::remove_speech,
        )
        .register(MessageType::GET_START_WITH_SYSTEM, start_with_system::get)
        .register(MessageType::SET_START_WITH_SYSTEM, start_with_system::set)
        .register(MessageType::GET_AIB_COMMAND, aib_command::get_aib_command)
        .register(
            MessageType::INSTALL_AIB_COMMAND,
            aib_command::install_aib_command,
        )
        .register(
            MessageType::UNINSTALL_AIB_COMMAND,
            aib_command::uninstall_aib_command,
        )
        // workspaces: a main project and its linked projects driven as one chat
        .register(MessageType::GET_WORKSPACES, workspaces::get_workspaces)
        .register(MessageType::CREATE_WORKSPACE, workspaces::create_workspace)
        .register(MessageType::UPDATE_WORKSPACE, workspaces::update_workspace)
        .register(MessageType::DELETE_WORKSPACE, workspaces::delete_workspace)
        .register(MessageType::LINK_PROJECT, workspaces::link_project)
        .register(MessageType::GET_GIT_STATE, workspaces::get_git_state)
        // the Git panel: reads through the safe git, and the user's own `git` and `gh` on a click
        .register(MessageType::GET_GIT_STATUS, git::get_status)
        .register(MessageType::GET_GIT_DIFF, git::get_diff)
        .register(MessageType::GET_GIT_HISTORY, git_history::get_history)
        .register(MessageType::GET_GIT_COMMIT, git_history::get_commit)
        .register(MessageType::GET_GIT_SUMMARY, git_summary::get_summary)
        .register(MessageType::GET_GIT_BRANCHES, git_summary::get_branches)
        .register(MessageType::STAGE_GIT_FILES, git::stage_files)
        .register(MessageType::UNSTAGE_GIT_FILES, git::unstage_files)
        .register(MessageType::CREATE_GIT_COMMIT, git::create_commit)
        .register(MessageType::PUSH_GIT_BRANCH, git::push_branch)
        .register(
            MessageType::CREATE_GIT_PULL_REQUEST,
            git::create_pull_request,
        )
        .register(
            MessageType::WRITE_GIT_COMMIT_MESSAGE,
            git::write_commit_message,
        )
        .register(MessageType::REVIEW_GIT_CHANGES, git::review_changes)
        .register(
            MessageType::EXPLAIN_GIT_CHANGES,
            change_explanations::explain_changes,
        )
        .register(
            MessageType::STOP_GIT_CHANGES_EXPLANATION,
            change_explanations::stop_explanation,
        )
        .register(
            MessageType::GET_GIT_CHANGES_EXPLANATION,
            change_explanations::get_explanation,
        )
        .register(
            MessageType::DELETE_GIT_CHANGES_EXPLANATION,
            change_explanations::delete_explanation,
        )
        .register(
            MessageType::ASK_GIT_CHANGES_EXPLANATION,
            change_explanations::ask_explanation,
        )
        .register(
            MessageType::CHECK_GIT_CHANGES_EXPLANATION,
            change_explanations::check_explanation,
        );
}

/// A JSON object from `(key, value)` pairs, in order.
pub(crate) fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

/// `payload.scope === 'project'`: any other value, or none, means the global scope.
pub(crate) fn is_project_scope(env: &crate::Envelope) -> bool {
    env.payload_str("scope") == Some("project")
}

/// Register this window's interest in a project's settings files; released when it goes away.
pub(crate) fn watch_project(ctx: &Ctx, working_dir: &str) {
    ctx.services.watch_project(&ctx.connection, working_dir);
}
