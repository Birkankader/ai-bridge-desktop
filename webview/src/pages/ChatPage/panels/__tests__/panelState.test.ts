import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const panel = vi.hoisted(() => ({ id: 'window-a' }));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => panel.id }));

import {
  PANEL_DEFAULT_PX,
  PANEL_MAX_PX,
  PANEL_MIN_PX,
  clampPanelHeight,
  isPanelOpen,
  persistPanelHeight,
  readPanelHeight,
  setPanelOpen,
  subscribePanels,
  togglePanel,
} from '../panelState';

describe('the bottom panels', () => {
  beforeEach(() => {
    panel.id = 'window-a';
    setPanelOpen('terminal', false);
    setPanelOpen('files', false);
    setPanelOpen('changes', false);
    window.localStorage.clear();
  });

  afterEach(() => {
    setPanelOpen('terminal', false);
    setPanelOpen('files', false);
    setPanelOpen('changes', false);
  });

  it('opens the changes in place of the others', () => {
    setPanelOpen('terminal', true);
    togglePanel('changes');
    expect(isPanelOpen('changes')).toBe(true);
    togglePanel('changes');
    expect(isPanelOpen('changes')).toBe(false);
  });

  it('opens one panel at a time: the chat has one foot, not two', () => {
    setPanelOpen('terminal', true);
    expect(isPanelOpen('terminal')).toBe(true);
    setPanelOpen('files', true);
    expect(isPanelOpen('terminal')).toBe(false);
    expect(isPanelOpen('files')).toBe(true);
    togglePanel('files');
    expect(isPanelOpen('files')).toBe(false);
  });

  it('keeps a height per window, clamped to what is usable', () => {
    persistPanelHeight('terminal', 333);
    expect(readPanelHeight('terminal')).toBe(333);
    panel.id = 'window-b';
    expect(readPanelHeight('terminal')).toBe(PANEL_DEFAULT_PX);
    panel.id = 'window-a';
    expect(readPanelHeight('terminal')).toBe(333);
    expect(clampPanelHeight(10)).toBe(PANEL_MIN_PX);
    expect(clampPanelHeight(10_000)).toBe(PANEL_MAX_PX);
    expect(clampPanelHeight(Number.NaN)).toBe(PANEL_DEFAULT_PX);
  });

  it('tells subscribers when a panel changes', () => {
    const seen: boolean[] = [];
    const unsubscribe = subscribePanels(() => seen.push(isPanelOpen('terminal')));
    setPanelOpen('terminal', true);
    setPanelOpen('terminal', false);
    unsubscribe();
    setPanelOpen('terminal', true);
    expect(seen).toEqual([true, false]);
  });
});
