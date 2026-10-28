import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DesktopAdapter } from '../DesktopAdapter';
import { getAdapter, resetAdapter } from '../index';
import * as BridgeModule from '@/api/bridge/Bridge';
import { _resetRuntimeCache } from '@/config/environment';
import { Route } from '@/router';
import { ClientEnv, MessageType } from '@/shared';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

describe('DesktopAdapter', () => {
  let request: ReturnType<typeof vi.fn>;
  let windowOpen: ReturnType<typeof vi.spyOn>;
  let windowClose: ReturnType<typeof vi.spyOn>;

  beforeEach(() => {
    request = vi.fn().mockResolvedValue({ ok: true });
    vi.spyOn(BridgeModule, 'getBridge').mockReturnValue({
      request,
      isConnected: true,
    } as unknown as ReturnType<typeof BridgeModule.getBridge>);
    windowOpen = vi.spyOn(window, 'open').mockReturnValue(null);
    windowClose = vi.spyOn(window, 'close').mockImplementation(() => {});
    vi.spyOn(console, 'log').mockImplementation(() => {});
    window.history.pushState({}, '', '/sessions/new?workingDir=%2Fwork%2Fproject%2F');
  });

  afterEach(() => {
    vi.restoreAllMocks();
    window.history.pushState({}, '', '/');
  });

  it('is the desktop adapter and is ready when the bridge is connected', () => {
    const adapter = new DesktopAdapter();

    expect(adapter.type).toBe(ClientEnv.DESKTOP);
    expect(adapter.isReady()).toBe(true);
  });

  it('opens a new chat window through the host, naming the project', async () => {
    await new DesktopAdapter().openNewTab();

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_NEW_TAB, { workingDir: '/work/project' });
  });

  it('opens a session through the host', async () => {
    await new DesktopAdapter().openSession('sess-1');

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_SESSION, { sessionId: 'sess-1', workingDir: '/work/project' });
  });

  it('opens the diff window through the host', async () => {
    await new DesktopAdapter().openDiff('toolu_42');

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_DIFF_TAB, { toolUseId: 'toolu_42', workingDir: '/work/project' });
  });

  it('opens settings through the host, at the page asked for', async () => {
    await new DesktopAdapter().openSettings(Route.SETTINGS_ABOUT);

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_SETTINGS, { path: '/settings/about', workingDir: '/work/project' });
  });

  it('opens settings with no page when none is asked for', async () => {
    await new DesktopAdapter().openSettings();

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_SETTINGS, { workingDir: '/work/project' });
  });

  it('opens an external URL through the host', async () => {
    await new DesktopAdapter().openUrl('https://example.com/docs?code=secret');

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_URL, { url: 'https://example.com/docs?code=secret' });
  });

  it('does not write a URL to the console beyond its origin', async () => {
    const log = vi.mocked(console.log);

    await new DesktopAdapter().openUrl('https://example.com/docs?code=secret');

    expect(log.mock.calls.flat().join(' ')).not.toContain('secret');
  });

  it('opens a file with its line, column and project', async () => {
    await new DesktopAdapter().openFile('/work/project/a.ts', 12, 3);

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_FILE, {
      filePath: '/work/project/a.ts',
      line: 12,
      column: 3,
      workingDir: '/work/project',
    });
  });

  it('turns a refused file open into an error carrying the path and the reason', async () => {
    request.mockResolvedValueOnce({ ok: false, reason: 'not-found' });

    await expect(new DesktopAdapter().openFile('/nope.ts')).rejects.toMatchObject({
      filePath: '/nope.ts',
      reason: 'not-found',
    });
  });

  it('opens a terminal through the host, and swallows a failure like the browser does', async () => {
    await new DesktopAdapter().openTerminal('/work/project');
    expect(request).toHaveBeenCalledWith(MessageType.OPEN_TERMINAL, { workingDir: '/work/project' });

    request.mockRejectedValueOnce(new Error('no terminal'));
    vi.spyOn(console, 'error').mockImplementation(() => {});
    await expect(new DesktopAdapter().openTerminal('/work/project')).resolves.toBeUndefined();
  });

  it('opens DevTools and restarts through the host', async () => {
    await new DesktopAdapter().openDevTools();
    await new DesktopAdapter().restartBackend();

    expect(request).toHaveBeenCalledWith(MessageType.OPEN_DEV_TOOLS, {});
    expect(request).toHaveBeenCalledWith(MessageType.RESTART_BACKEND);
  });

  it('never opens or closes a window by itself', async () => {
    const adapter = new DesktopAdapter();

    await adapter.openNewTab();
    await adapter.openSession('s');
    await adapter.openDiff('t');
    await adapter.openSettings(Route.SETTINGS_MODEL);
    await adapter.openUrl('https://example.com');

    expect(windowOpen).not.toHaveBeenCalled();
    expect(windowClose).not.toHaveBeenCalled();
  });

  it('passes a host refusal on to the caller', async () => {
    request.mockRejectedValueOnce(new Error('window limit'));

    await expect(new DesktopAdapter().openNewTab()).rejects.toThrow('window limit');
  });
});

describe('adapter selection', () => {
  beforeEach(() => {
    resetAdapter();
    _resetRuntimeCache();
    vi.spyOn(console, 'log').mockImplementation(() => {});
  });
  afterEach(() => {
    resetAdapter();
    delete markers().__TAURI_INTERNALS__;
    _resetRuntimeCache();
    vi.restoreAllMocks();
  });

  it('inside Tauri the desktop adapter is the one in use', () => {
    markers().__TAURI_INTERNALS__ = {};

    expect(getAdapter()).toBeInstanceOf(DesktopAdapter);
    expect(getAdapter().type).toBe(ClientEnv.DESKTOP);
  });

  it('it is the only adapter: there is no other to pick', () => {
    expect(getAdapter()).toBeInstanceOf(DesktopAdapter);
    expect(getAdapter()).toBe(getAdapter());
  });
});
