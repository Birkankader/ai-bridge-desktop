import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';

vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window-a' }));
// The dock's panels are not this test's subject.
vi.mock('../../panels/TerminalPanel', () => ({ TerminalPanel: () => null }));
vi.mock('../../panels/FilesPanel', () => ({ FilesPanel: () => null }));
vi.mock('../../panels/GitPanel', () => ({ GitPanel: () => null }));
vi.mock('../../panels/PreviewPanel', () => ({ PreviewPanel: () => null }));
vi.mock('../../panels/ChangesPanel', () => ({ ChangesPanel: () => null }));

import { resetPanelLayout, setPanelDock, setPanelOpen } from '../../panels/panelState';
import { useTaskBoardLayout } from '../useTaskBoardLayout';

let watched: { fire: () => void; options?: ResizeObserverOptions } | null = null;
beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  watched = null;
  vi.stubGlobal('ResizeObserver', class {
    constructor(private readonly fire: () => void) {}
    observe(_element: Element, options?: ResizeObserverOptions) { watched = { fire: this.fire, options }; }
    disconnect() {}
  });
});
afterEach(() => { vi.unstubAllGlobals(); });

/** The chat page's box, whose width the test sets. */
function page(width: number) {
  const box = document.createElement('div');
  let now = width;
  Object.defineProperty(box, 'clientWidth', { get: () => now });
  return { ref: { current: box }, resize: (next: number) => { now = next; act(() => watched!.fire()); } };
}

describe('where the subtasks panel stands', () => {
  it('is beside the chat while that leaves the chat its room, and over it in a narrower window', () => {
    const chat = page(1000);
    const { result } = renderHook(() => useTaskBoardLayout(chat.ref, true));
    expect(result.current).toMatchObject({ width: 360, docked: true });
    chat.resize(800);
    expect(result.current.docked).toBe(false);
  });

  it('leaves an open side dock its room too, and goes over it where there is none', () => {
    const chat = page(1000);
    const { result } = renderHook(() => useTaskBoardLayout(chat.ref, true));
    act(() => setPanelOpen('files', true));
    expect(result.current.docked).toBe(true);
    chat.resize(900);
    expect(result.current.docked).toBe(false);
    // At the foot the panels take no width.
    act(() => setPanelDock('bottom'));
    expect(result.current.docked).toBe(true);
  });

  it("hears of every change of the page's width, also when only its padding gives way", () => {
    renderHook(() => useTaskBoardLayout(page(1000).ref, true));
    expect(watched?.options).toEqual({ box: 'border-box' });
  });
});
