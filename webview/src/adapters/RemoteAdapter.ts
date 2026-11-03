import { DesktopAdapter } from './DesktopAdapter';
import type { WindowChrome, WindowThemeName } from './HostAdapter';
import { readWorkingDirFromUrl } from '@/contexts/workingDirParam';

/**
 * The adapter of a page on a paired device. What a desktop window asks the host to open, this page opens
 * in a tab of its own browser, where the user is looking. It has no window frame to speak of, and the
 * rest of what the host does (dialogs, the desktop's file manager) goes to the computer as on a window
 * and is refused there, with a reason, rather than happening out of sight.
 *
 * `noopener` matters beyond safety: a tab opened without it copies this tab's sessionStorage, and with
 * it the name of this tab's connection.
 */
export class RemoteAdapter extends DesktopAdapter {
  private openTab(path: string, workingDir?: string | null): void {
    const dir = workingDir ?? readWorkingDirFromUrl();
    const query = dir ? `?workingDir=${encodeURIComponent(dir)}` : '';
    window.open(`${path}${query}`, '_blank', 'noopener');
  }

  override async openNewTab(): Promise<void> {
    this.openTab('/sessions/new');
  }

  override async openSession(sessionId: string, workingDir?: string): Promise<void> {
    this.openTab(`/sessions/${encodeURIComponent(sessionId)}`, workingDir);
  }

  override async openDiff(toolUseId: string): Promise<void> {
    this.openTab(`/diff/${encodeURIComponent(toolUseId)}`);
  }

  override async openUrl(url: string): Promise<void> {
    const { protocol } = new URL(url);
    if (protocol !== 'http:' && protocol !== 'https:') throw new Error('Only web addresses open here.');
    window.open(url, '_blank', 'noopener,noreferrer');
  }

  override async windowChrome(): Promise<WindowChrome> {
    return { decorated: true, maximized: false, platform: 'windows' };
  }

  override async windowReady(): Promise<void> {}

  override async windowStartDragging(): Promise<void> {}

  override async setWindowTheme(_theme: WindowThemeName): Promise<void> {}

  override async setTaskbarState(_running: boolean, _attention: boolean): Promise<void> {}
}
