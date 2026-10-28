import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import { _resetRuntimeCache } from '@/config/environment';
import { useDesktopDropHighlight } from '../useDesktopDropHighlight';

/**
 * The desktop host owns file drops (`dragDropEnabled`), so the page gets no HTML5 dragover for
 * them. The host's enter / over / leave / drop events drive the same highlight instead.
 */

type DragEvent = { payload: { type: 'enter' | 'over' | 'leave' | 'drop'; paths?: string[] } };
const tauri = vi.hoisted(() => ({
  handler: null as ((event: DragEvent) => void) | null,
  unlisten: vi.fn(),
  onDragDropEvent: vi.fn(),
}));
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ onDragDropEvent: tauri.onDragDropEvent }),
}));

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

function Host({ onOver }: { onOver: (over: boolean) => void }) {
  useDesktopDropHighlight(onOver);
  return null;
}

const emit = (type: DragEvent['payload']['type']) => act(() => { tauri.handler?.({ payload: { type, paths: ['C:\\a.txt'] } }); });
const settle = () => act(async () => { await Promise.resolve(); });

beforeEach(() => {
  tauri.handler = null;
  tauri.unlisten.mockReset();
  tauri.onDragDropEvent.mockReset().mockImplementation(async (handler: (event: DragEvent) => void) => {
    tauri.handler = handler;
    return tauri.unlisten;
  });
  markers().__TAURI_INTERNALS__ = {};
  _resetRuntimeCache();
});

afterEach(() => {
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});

describe('useDesktopDropHighlight', () => {
  it('shows the highlight on enter and over, and hides it on leave and drop', async () => {
    const onOver = vi.fn();
    render(<Host onOver={onOver} />);
    await settle();
    expect(tauri.onDragDropEvent).toHaveBeenCalledTimes(1);

    emit('enter');
    expect(onOver).toHaveBeenLastCalledWith(true);
    emit('over');
    expect(onOver).toHaveBeenLastCalledWith(true);
    emit('leave');
    expect(onOver).toHaveBeenLastCalledWith(false);
    emit('enter');
    emit('drop');
    expect(onOver).toHaveBeenLastCalledWith(false);
  });

  it('stops listening, and clears the highlight, when the composer goes away', async () => {
    const onOver = vi.fn();
    const { unmount } = render(<Host onOver={onOver} />);
    await settle();
    emit('enter');

    unmount();
    expect(tauri.unlisten).toHaveBeenCalledTimes(1);
    expect(onOver).toHaveBeenLastCalledWith(false);
  });

  it('stops at once when it is unmounted before the host has answered', async () => {
    let resolve!: (stop: () => void) => void;
    tauri.onDragDropEvent.mockImplementation(() => new Promise((r) => { resolve = r; }));
    const { unmount } = render(<Host onOver={vi.fn()} />);
    unmount();
    await act(async () => { resolve(tauri.unlisten); await Promise.resolve(); });
    expect(tauri.unlisten).toHaveBeenCalledTimes(1);
  });

  it('does nothing outside the desktop app, where the HTML5 events do the work', async () => {
    delete markers().__TAURI_INTERNALS__;
    _resetRuntimeCache();
    render(<Host onOver={vi.fn()} />);
    await settle();
    expect(tauri.onDragDropEvent).not.toHaveBeenCalled();
  });
});
