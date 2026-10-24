import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';

// The reporter's only dependency is the bridge singleton; everything it sends goes through sendRaw.
const bridge = vi.hoisted(() => ({
  sendRaw: vi.fn<(message: IPCMessage) => boolean>(),
  getBridge: vi.fn(),
}));
vi.mock('@/api/bridge/Bridge', () => ({ getBridge: bridge.getBridge }));

import { reportClientError } from '../reportClientError';

/** The one frame the reporter handed to sendRaw. */
function reported(): IPCMessage {
  expect(bridge.sendRaw).toHaveBeenCalledOnce();
  return bridge.sendRaw.mock.calls[0]![0];
}

beforeEach(() => {
  bridge.sendRaw.mockReset().mockReturnValue(true);
  bridge.getBridge.mockReset().mockImplementation(() => ({ sendRaw: bridge.sendRaw }));
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('reportClientError', () => {
  it('sends a CLIENT_ERROR with message, stack, componentStack and source', () => {
    const error = new Error('render exploded');

    reportClientError(error, { source: 'render', componentStack: '\n    at Broken (Broken.tsx:1)' });

    const message = reported();
    expect(message.type).toBe(MessageType.CLIENT_ERROR);
    expect(message.payload).toEqual({
      message: 'render exploded',
      stack: error.stack,
      componentStack: '\n    at Broken (Broken.tsx:1)',
      source: 'render',
    });
    expect(typeof message.timestamp).toBe('number');
  });

  it('is a fire-and-forget CLIENT_ERROR: no requestId, so the backend never has to answer', () => {
    reportClientError(new Error('x'), { source: 'render' });

    expect(reported().requestId).toBeUndefined();
  });

  it('defaults the component stack to an empty string and keeps each source verbatim', () => {
    for (const source of ['render', 'window.onerror', 'unhandledrejection'] as const) {
      bridge.sendRaw.mockClear();
      reportClientError(new Error('x'), { source });
      expect(reported().payload).toMatchObject({ componentStack: '', source });
    }
  });

  it('stringifies a thrown non-Error value', () => {
    reportClientError('plain string rejection', { source: 'unhandledrejection' });

    expect(reported().payload).toMatchObject({ message: 'plain string rejection', source: 'unhandledrejection' });
  });

  it('stringifies objects and nullish values instead of dropping them', () => {
    reportClientError({ code: 42 }, { source: 'unhandledrejection' });
    expect(reported().payload).toMatchObject({ message: '[object Object]' });

    bridge.sendRaw.mockClear();
    reportClientError(undefined, { source: 'unhandledrejection' });
    expect(reported().payload).toMatchObject({ message: 'undefined' });
  });

  it('sends an empty stack when the error has none', () => {
    const error = new Error('stackless');
    error.stack = undefined;

    reportClientError(error, { source: 'render' });

    expect(reported().payload).toMatchObject({ message: 'stackless', stack: '' });
  });

  it('does not throw when the bridge drops the message (sendRaw returns false)', () => {
    bridge.sendRaw.mockReturnValue(false);

    expect(() => reportClientError(new Error('x'), { source: 'render' })).not.toThrow();
    expect(bridge.sendRaw).toHaveBeenCalledOnce();
  });

  it('does not throw when sendRaw throws', () => {
    bridge.sendRaw.mockImplementation(() => { throw new Error('socket exploded'); });

    expect(() => reportClientError(new Error('x'), { source: 'render' })).not.toThrow();
  });

  it('does not throw when the bridge cannot even be created', () => {
    bridge.getBridge.mockImplementation(() => { throw new Error('no bridge'); });

    expect(() => reportClientError(new Error('x'), { source: 'render' })).not.toThrow();
    expect(bridge.sendRaw).not.toHaveBeenCalled();
  });
});

describe('installGlobalErrorHooks', () => {
  // The "already installed" guard is module-level state, so each case imports a fresh copy.
  const added: Array<{ type: string; listener: EventListenerOrEventListenerObject }> = [];

  beforeEach(() => {
    vi.resetModules();
    added.length = 0;
    const realAdd = window.addEventListener.bind(window);
    vi.spyOn(window, 'addEventListener').mockImplementation(((type: string, listener: EventListenerOrEventListenerObject, options?: boolean | AddEventListenerOptions) => {
      if (type === 'error' || type === 'unhandledrejection') added.push({ type, listener });
      realAdd(type, listener, options);
    }) as typeof window.addEventListener);
  });

  afterEach(() => {
    // The hooks live on the shared window; take ours off again so no case hears another's events.
    for (const { type, listener } of added) window.removeEventListener(type, listener);
    added.length = 0;
  });

  async function freshModule() {
    return import('../reportClientError');
  }

  it('installs the two listeners once, however often it is called', async () => {
    const { installGlobalErrorHooks } = await freshModule();

    installGlobalErrorHooks();
    installGlobalErrorHooks();
    installGlobalErrorHooks();

    expect(added.map(entry => entry.type).sort()).toEqual(['error', 'unhandledrejection']);
  });

  it('reports a window error exactly once, as window.onerror', async () => {
    const { installGlobalErrorHooks } = await freshModule();
    installGlobalErrorHooks();
    installGlobalErrorHooks();
    const error = new Error('uncaught in a handler');

    window.dispatchEvent(new ErrorEvent('error', { error, message: error.message }));

    expect(bridge.sendRaw).toHaveBeenCalledOnce();
    expect(bridge.sendRaw.mock.calls[0]![0].payload).toMatchObject({
      message: 'uncaught in a handler',
      stack: error.stack,
      source: 'window.onerror',
    });
  });

  it('falls back to the event message when the error object is missing (cross-origin scripts)', async () => {
    const { installGlobalErrorHooks } = await freshModule();
    installGlobalErrorHooks();

    window.dispatchEvent(new ErrorEvent('error', { message: 'Script error.' }));

    expect(bridge.sendRaw).toHaveBeenCalledOnce();
    expect(bridge.sendRaw.mock.calls[0]![0].payload).toMatchObject({ message: 'Script error.', source: 'window.onerror' });
  });

  it('reports an unhandled rejection exactly once, as unhandledrejection', async () => {
    const { installGlobalErrorHooks } = await freshModule();
    installGlobalErrorHooks();
    installGlobalErrorHooks();
    const reason = new Error('promise nobody awaited');

    window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason }));

    expect(bridge.sendRaw).toHaveBeenCalledOnce();
    expect(bridge.sendRaw.mock.calls[0]![0].payload).toMatchObject({
      message: 'promise nobody awaited',
      stack: reason.stack,
      source: 'unhandledrejection',
    });
  });

  it('reports a non-Error rejection reason as text', async () => {
    const { installGlobalErrorHooks } = await freshModule();
    installGlobalErrorHooks();

    window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason: 'just a string' }));

    expect(bridge.sendRaw.mock.calls[0]![0].payload).toMatchObject({ message: 'just a string', source: 'unhandledrejection' });
  });

  it('keeps the page alive when reporting itself fails', async () => {
    const { installGlobalErrorHooks } = await freshModule();
    installGlobalErrorHooks();
    bridge.sendRaw.mockImplementation(() => { throw new Error('socket exploded'); });

    expect(() => window.dispatchEvent(Object.assign(new Event('unhandledrejection'), { reason: new Error('y') }))).not.toThrow();
  });
});
