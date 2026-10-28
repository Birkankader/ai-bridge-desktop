import type { ClientEnv } from '../shared';
import type { Route } from '../router';

/**
 * Host Adapter Interface
 *
 * The operations that need the operating system, and so go through the Rust host:
 * windows, files, the terminal, DevTools, the browser. DesktopAdapter is the only
 * implementation; the interface keeps the callers and their test doubles apart
 * from it.
 */
export interface HostAdapter {
  /**
   * The environment this adapter handles
   */
  readonly type: ClientEnv;

  /**
   * Open a new chat window: asks the host (OPEN_NEW_TAB) to open it.
   */
  openNewTab(): Promise<void>;

  /**
   * Open an existing session in a window: asks the host (OPEN_SESSION) to open,
   * or focus, the window showing that session.
   */
  openSession(sessionId: string): Promise<void>;

  /**
   * Open the review for a proposed file edit in a window of its own: asks the
   * host (OPEN_DIFF_TAB) to open the review window.
   */
  openDiff(toolUseId: string): Promise<void>;

  /**
   * Open settings in a window of their own: asks the host (OPEN_SETTINGS) to open
   * a settings window.
   *
   * @param route which settings page to land on (e.g. `Route.SETTINGS_ABOUT`).
   *   Omit to land on the settings landing page. Callers that need to respect
   *   the user's same-window/new-window preference should go through
   *   `openSettingsAt()` rather than calling this directly.
   */
  openSettings(route?: Route): Promise<void>;

  /**
   * Open a file, optionally focusing a 1-based line/column: asks the host
   * (OPEN_FILE), which opens it with the "open files with" editor.
   */
  openFile(filePath: string, line?: number, column?: number): Promise<void>;

  /**
   * Open Claude in an external terminal: asks the host (OPEN_TERMINAL).
   */
  openTerminal(workingDir: string): Promise<void>;

  /**
   * Open the DevTools of the focused window: asks the host (OPEN_DEV_TOOLS).
   *
   * Offered from the settings screen only. No key is bound to it, so the chat
   * never swallows a shortcut that belongs to the page (issue #333).
   */
  openDevTools(): Promise<void>;

  /**
   * Open a URL in the operating system's browser: asks the host (OPEN_URL).
   */
  openUrl(url: string): Promise<void>;

  /**
   * Trigger a restart of the host's chat processes (RESTART_BACKEND).
   */
  restartBackend(): Promise<void>;

  /**
   * Check if the adapter is ready to use
   */
  isReady(): boolean;
}
