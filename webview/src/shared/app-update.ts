/**
 * Payloads of updating AI Bridge itself (not the Claude Code CLI: see `cli-update.ts`).
 *
 * NOTE: This is the only copy of this file (see `shared/CLAUDE.md`). The Rust core builds the same
 * shapes in `desktop/crates/ai-bridge-core/src/app_update` and `handlers/app_update.rs`; change
 * both together.
 */

/** A newer AI Bridge than the running one: the payload of UPDATE_AVAILABLE. */
export interface AppUpdateInfo {
  /** The version on offer, e.g. `0.14.0`. */
  version: string;
  /** The version that is running. */
  currentVersion: string;
  /** The release notes of the feed, when it has any. */
  notes?: string;
  /** When the release was published (RFC 3339), when the feed says. */
  date?: string;
}

/** How a check of the feed ended: the payload of UPDATE_CHECKED. */
export interface AppUpdateChecked {
  /** When, in milliseconds since 1970. */
  checkedAt: number;
  /** Why the feed could not be read; absent when it answered. */
  checkError?: string;
}

/**
 * The ACK of CHECK_FOR_UPDATE. Asked with `{ cached: true }` an `ok` one also carries how the last
 * check ended ({@link AppUpdateChecked}), once one was made since the app started.
 */
export type CheckForUpdateResult =
  | ({ status: 'ok'; available: true } & AppUpdateInfo & Partial<AppUpdateChecked>)
  | ({ status: 'ok'; available: false; currentVersion: string } & Partial<AppUpdateChecked>)
  /** This build has no update feed. */
  | { status: 'disabled'; reason: 'not-configured' }
  | { status: 'error'; error: string };

/** The payload of INSTALL_UPDATE. */
export interface InstallUpdateRequest {
  /**
   * The user's "Install anyway": give up the background tasks the CLIs are running (the install ends
   * them). The other reasons to wait are never given up.
   */
  allowBackgroundTasks?: boolean;
}

/**
 * Why an install waits: the work it would cut off. `backgroundTasks` is the only one that
 * `allowBackgroundTasks` overrides. `rewind`: files are being restored (REWIND_CODE); cutting that off
 * would leave the project half rewound. `mcpConfig`: an MCP server setting is being saved
 * (ADD_MCP_SERVER, REMOVE_MCP_SERVER, CLEAR_MCP_SERVER_AUTH run `claude mcp add-json`, `remove` and
 * `logout`); cutting that off would leave the CLI's configuration half written.
 */
export type InstallBusyReason =
  | 'reply'
  | 'cliUpdate'
  | 'harnessInstall'
  | 'mcpSignIn'
  | 'rewind'
  | 'mcpConfig'
  | 'backgroundTasks';

/** The ACK of INSTALL_UPDATE. */
export type InstallUpdateResult =
  | { status: 'ok' }
  /** Work is running that the install would cut off; nothing was installed. `count` goes with `backgroundTasks`. */
  | { status: 'busy'; reason: InstallBusyReason; count?: number }
  | { status: 'error'; error: string };

/**
 * UPDATE_PROGRESS: a download figure (`downloaded`, `total` in bytes), or the phase it moved to.
 * `busy`, `postponed` and `failed` end the install without the app restarting. `postponed` ends only an
 * automatic install (the core installs by itself once the app has been idle, `autoInstallUpdates`): the
 * person came back, or work started, while it downloaded. Nothing failed and the update is on offer again.
 */
export interface AppUpdateProgress {
  downloaded?: number;
  total?: number;
  phase?: 'installing' | 'busy' | 'postponed' | 'failed';
  /** With `phase: 'busy'`: why, as in the ACK. */
  reason?: InstallBusyReason;
  /** With `reason: 'backgroundTasks'`: how many are running. */
  count?: number;
  /** With `phase: 'failed'`. */
  error?: string;
}

/**
 * The refusal ACK of a message that the core turns away because an update is being installed
 * (SEND_MESSAGE, PREWARM_SESSION, CREATE_SESSION, UPDATE_CLI, INSTALL_HARNESS, AUTHENTICATE_MCP_SERVER,
 * REWIND_CODE, and SEND_CONTROL_REQUEST when it would start a CLI or its subtype is not one that only
 * changes or reads the state of a session: `/btw` makes a model call and `/reload-plugins` can install
 * plugins and start MCP servers). An ordinary error ACK with a `reason` on it.
 */
export const UPDATE_INSTALLING_REASON = 'updateInstalling';
