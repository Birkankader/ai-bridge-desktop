//! The applications around the app: the editors and terminals it can open, and the operating
//! system's sounds (R2a of ADR section 9.2).
//!
//! | Module | Ports (`backend/src/...`) |
//! |---|---|
//! | [`catalog`] | `core/features/appDetection/{editorCatalog,terminalCatalog}.ts` |
//! | [`detect`], [`probes`], [`registry`] | `core/features/{detectEditors,detectTerminals}.ts`, `appDetection/{resolveApp,resolveWindows}.ts` |
//! | [`custom`] | `core/features/appDetection/customIntegration.ts` |
//! | [`launch`], [`open`] | `bridge/browser-bridge.ts` (`openFile`, `launchApp`, `launchOsDefault`, `openTerminal`) |
//! | [`sounds`] | `system-sounds/{scanner,player}.ts` |
//!
//! Everything that reaches the machine does so through a trait ([`probes::AppProbes`],
//! [`launch::Launcher`], [`sounds::SoundPlayer`]), so the detection, the choice of what to launch
//! and the sound list are tested without a registry, an editor or a loudspeaker.

pub mod catalog;
pub mod custom;
pub mod detect;
pub mod launch;
pub mod open;
pub mod probes;
pub mod registry;
pub mod sounds;

use crate::files::content_search::ContentSearches;
use crate::files::FileIndex;
use detect::AppDetector;
use sounds::SystemSounds;
use std::sync::Arc;

/// What the handlers of this milestone share through [`crate::Services`].
pub struct AppServices {
    /// `GET_AVAILABLE_EDITORS` / `GET_AVAILABLE_TERMINALS`.
    pub detector: Arc<AppDetector>,
    /// `LIST_SYSTEM_SOUNDS` / `PLAY_SYSTEM_SOUND`.
    pub sounds: Arc<SystemSounds>,
    /// `LIST_PROJECT_FILES`.
    pub files: Arc<FileIndex>,
    /// `SEARCH_PROJECT_CONTENT`: each window's running search.
    pub content_searches: Arc<ContentSearches>,
}

impl AppServices {
    /// This machine.
    pub fn native() -> Self {
        Self {
            detector: Arc::new(AppDetector::native()),
            sounds: Arc::new(SystemSounds::native()),
            files: Arc::new(FileIndex::new()),
            content_searches: Arc::default(),
        }
    }
}
