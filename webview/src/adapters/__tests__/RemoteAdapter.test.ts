import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const bridge = vi.hoisted(() => ({
  request: vi.fn(),
  sendRaw: vi.fn(),
  isConnected: true,
}));
vi.mock('../../api/bridge/Bridge', () => ({ getBridge: () => bridge }));

import { RemoteAdapter } from '../RemoteAdapter';

describe('RemoteAdapter', () => {
  let open: ReturnType<typeof vi.fn>;
  const adapter = new RemoteAdapter();

  beforeEach(() => {
    open = vi.fn();
    vi.stubGlobal('open', open);
    window.history.pushState({}, '', '/sessions/a?workingDir=%2Fproject');
    bridge.request.mockReset();
    bridge.sendRaw.mockReset();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    window.history.pushState({}, '', '/');
  });

  it('opens a tab here instead of a window on the computer, sharing nothing with this tab', async () => {
    await adapter.openNewTab();
    await adapter.openSession('s 1');
    await adapter.openSession('s2', '/other');
    await adapter.openDiff('tool');
    expect(open.mock.calls).toEqual([
      ['/sessions/new?workingDir=%2Fproject', '_blank', 'noopener'],
      ['/sessions/s%201?workingDir=%2Fproject', '_blank', 'noopener'],
      ['/sessions/s2?workingDir=%2Fother', '_blank', 'noopener'],
      ['/diff/tool?workingDir=%2Fproject', '_blank', 'noopener'],
    ]);
    expect(bridge.request).not.toHaveBeenCalled();
  });

  it('opens web addresses in this browser and nothing else', async () => {
    await adapter.openUrl('https://example.com/a');
    expect(open).toHaveBeenCalledWith('https://example.com/a', '_blank', 'noopener,noreferrer');
    await expect(adapter.openUrl('file:///etc/passwd')).rejects.toThrow();
    await expect(adapter.openUrl('javascript:alert(1)')).rejects.toThrow();
    expect(open).toHaveBeenCalledTimes(1);
  });

  it('has no window frame to ask the computer about', async () => {
    await expect(adapter.windowChrome()).resolves.toMatchObject({ decorated: true });
    await adapter.windowReady();
    await adapter.setWindowTheme('dark');
    await adapter.setTaskbarState(true, false);
    await adapter.windowStartDragging();
    expect(bridge.request).not.toHaveBeenCalled();
    expect(bridge.sendRaw).not.toHaveBeenCalled();
  });

  it('leaves the rest to the computer, which answers with why not', async () => {
    bridge.request.mockRejectedValue(new Error('refused'));
    await expect(adapter.revealPath('/x')).rejects.toThrow('refused');
    expect(bridge.request).toHaveBeenCalledTimes(1);
  });
});
