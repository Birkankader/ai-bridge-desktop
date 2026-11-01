import { MessageType, ClientEnv } from '../shared';
import type { HostAdapter, WindowChrome, WindowThemeName } from './HostAdapter';
import { getBridge } from '../api/bridge/Bridge';
import { assertFileOpened } from './openFileResult';
import { urlOriginForLog } from './logUrl';
import { readWorkingDirFromUrl } from '@/contexts/workingDirParam';

/**
 * Desktop Adapter (AI Bridge, Tauri)
 *
 * Every action that needs the operating system goes through the Rust host over Tauri IPC, as a
 * request the host answers. Nothing here calls `window.open` or `window.close`: a Tauri webview
 * cannot open a second window that way, and the host is the only one who knows which windows exist.
 * In-page navigation (React Router) is not an adapter job and stays in the pages.
 *
 * Window-opening requests also carry the project (`workingDir`, read off the URL like openFile
 * does) because a new window starts with nothing but what it is told: the host cannot ask which
 * project a window is in.
 */
export class DesktopAdapter implements HostAdapter {
  readonly type = ClientEnv.DESKTOP;

  isReady(): boolean {
    return getBridge().isConnected;
  }

  async openNewTab(): Promise<void> {
    await getBridge().request(MessageType.OPEN_NEW_TAB, { workingDir: readWorkingDirFromUrl() });
    console.log('[DesktopAdapter] Sent OPEN_NEW_TAB');
  }

  async openSession(sessionId: string, workingDir?: string): Promise<void> {
    await getBridge().request(MessageType.OPEN_SESSION, { sessionId, workingDir: workingDir ?? readWorkingDirFromUrl() });
    console.log('[DesktopAdapter] Sent OPEN_SESSION:', sessionId);
  }

  // The review window is a window of the host, so the host opens it (OPEN_DIFF_TAB), naming the
  // tool call whose edit is under review. The window loads `/diff/<toolUseId>` and fetches the
  // change itself with GET_DIFF_PREVIEW.
  async openDiff(toolUseId: string): Promise<void> {
    await getBridge().request(MessageType.OPEN_DIFF_TAB, { toolUseId, workingDir: readWorkingDirFromUrl() });
    console.log('[DesktopAdapter] Sent OPEN_DIFF_TAB:', toolUseId);
  }

  async openFile(filePath: string, line?: number, column?: number): Promise<void> {
    // Carry the project so the host can resolve "open files with" per project (issue #7).
    const workingDir = readWorkingDirFromUrl();
    const res = await getBridge().request(MessageType.OPEN_FILE, {
      filePath,
      line,
      column,
      workingDir,
    });
    assertFileOpened(res, filePath);
    console.log('[DesktopAdapter] Sent OPEN_FILE:', filePath, line ?? '');
  }

  async openTerminal(workingDir: string): Promise<void> {
    try {
      await getBridge().request(MessageType.OPEN_TERMINAL, { workingDir });
      console.log('[DesktopAdapter] Sent OPEN_TERMINAL:', workingDir);
    } catch (error) {
      // A terminal that cannot be started must not break the caller's click.
      console.error('[DesktopAdapter] Failed to open terminal:', error);
    }
  }

  async openDevTools(): Promise<void> {
    await getBridge().request(MessageType.OPEN_DEV_TOOLS, {});
    console.log('[DesktopAdapter] Sent OPEN_DEV_TOOLS');
  }

  async openUrl(url: string): Promise<void> {
    await getBridge().request(MessageType.OPEN_URL, { url });
    console.log('[DesktopAdapter] Sent OPEN_URL:', urlOriginForLog(url));
  }

  async restartBackend(): Promise<void> {
    await getBridge().request(MessageType.RESTART_BACKEND);
    console.log('[DesktopAdapter] Sent RESTART_BACKEND');
  }

  async windowMinimize(): Promise<void> {
    await getBridge().request(MessageType.WINDOW_MINIMIZE);
  }

  async windowToggleMaximize(): Promise<void> {
    await getBridge().request(MessageType.WINDOW_TOGGLE_MAXIMIZE);
  }

  async windowClose(): Promise<void> {
    await getBridge().request(MessageType.WINDOW_CLOSE);
  }

  async windowStartDragging(): Promise<void> {
    // Fire and forget: a drag has no answer worth waiting for.
    getBridge().sendRaw({ type: MessageType.WINDOW_START_DRAGGING, payload: {}, timestamp: Date.now() });
  }

  async windowReady(): Promise<void> {
    getBridge().sendRaw({ type: MessageType.WINDOW_READY, payload: {}, timestamp: Date.now() });
  }

  async windowChrome(): Promise<WindowChrome> {
    return getBridge().request<WindowChrome>(MessageType.GET_WINDOW_CHROME, {});
  }

  async setWindowTheme(theme: WindowThemeName): Promise<void> {
    getBridge().sendRaw({ type: MessageType.SET_WINDOW_THEME, payload: { theme }, timestamp: Date.now() });
  }

  async setTaskbarState(running: boolean, attention: boolean): Promise<void> {
    getBridge().sendRaw({ type: MessageType.SET_TASKBAR_STATE, payload: { running, attention }, timestamp: Date.now() });
  }

  async revealPath(path: string, workingDir?: string | null): Promise<void> {
    await getBridge().request(MessageType.REVEAL_PATH, { path, workingDir: workingDir ?? readWorkingDirFromUrl() });
  }
}
