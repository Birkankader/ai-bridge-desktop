import type { ClientEnv } from '../shared';

/** What the host says about this window's frame (GET_WINDOW_CHROME). */
export interface WindowChrome {
  /** The OS draws the title bar; when false the app header is the title bar. */
  decorated: boolean;
  maximized: boolean;
  /** For the wording of file-manager actions ("Reveal in Explorer" and so on). */
  platform: 'windows' | 'macos' | 'linux';
}

/** The palettes a window frame follows. */
export type WindowThemeName = 'light' | 'dark';

/**
 * Host Adapter Interface
 *
 * The operations that need the operating system, and so go through the Rust host:
 * windows, files, the terminal, DevTools, the browser. DesktopAdapter is the
 * implementation, with RemoteAdapter over it for a page on a paired device; the
 * interface keeps the callers and their test doubles apart from them.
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
   * or focus, the window showing that session. [workingDir] is the session's own
   * folder when it is not this window's (a row of another environment).
   */
  openSession(sessionId: string, workingDir?: string): Promise<void>;

  /**
   * Open the review for a proposed file edit in a window of its own: asks the
   * host (OPEN_DIFF_TAB) to open the review window.
   */
  openDiff(toolUseId: string): Promise<void>;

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

  /** Minimize this window (WINDOW_MINIMIZE). */
  windowMinimize(): Promise<void>;

  /** Maximize this window, or restore it when it is maximized (WINDOW_TOGGLE_MAXIMIZE). */
  windowToggleMaximize(): Promise<void>;

  /** Close this window through the OS close path (WINDOW_CLOSE). */
  windowClose(): Promise<void>;

  /** Begin dragging this window from its title bar (WINDOW_START_DRAGGING). */
  windowStartDragging(): Promise<void>;

  /** The page has painted: show this window, opened hidden (WINDOW_READY). */
  windowReady(): Promise<void>;

  /** Whether this window draws its own title bar, and whether it is maximized (GET_WINDOW_CHROME). */
  windowChrome(): Promise<WindowChrome>;

  /** Follow a palette in this window's frame and background (SET_WINDOW_THEME). */
  setWindowTheme(theme: WindowThemeName): Promise<void>;

  /** Taskbar progress while a turn runs, and attention when the user is needed (SET_TASKBAR_STATE). */
  setTaskbarState(running: boolean, attention: boolean): Promise<void>;

  /** Show a file in the OS file manager, selected (REVEAL_PATH). */
  revealPath(path: string, workingDir?: string | null): Promise<void>;

  /**
   * Trigger a restart of the host's chat processes (RESTART_BACKEND).
   */
  restartBackend(): Promise<void>;

  /**
   * Check if the adapter is ready to use
   */
  isReady(): boolean;
}
