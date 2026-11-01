//! Settings: the app's own (`~/.ai-bridge/settings.js`, `<project>/.ai-bridge/settings.json`),
//! Claude Code's (`~/.claude/settings.json` and project `.claude/`), the atomic JSON they are
//! written with, the one-time import of the previous installation's data, and the watcher that
//! tells the UI when any of them changes outside the app.

pub mod app;
pub mod atomic_json;
pub mod claude;
pub mod defaults;
pub mod legacy_data;
pub mod watcher;

pub use app::{
    generate_settings_content, parse_settings_source, validate_setting, AppSettings, Merged,
    SaveResult, SettingsFileProblem,
};
pub use defaults::{
    apply_legacy_harness, default_settings, is_global_only_key, is_known_key, is_launch_key,
    APP_WIDE_KEYS, LAUNCH_KEYS, LEGACY_HARNESS,
};
pub use watcher::SettingsWatcher;
