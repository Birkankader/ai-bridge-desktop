import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook } from '@testing-library/react';

const hoisted = vi.hoisted(() => ({
  windowStartDragging: vi.fn(() => Promise.resolve()),
  windowToggleMaximize: vi.fn(() => Promise.resolve()),
}));

vi.mock('@/adapters', () => ({
  getAdapter: () => ({
    windowStartDragging: hoisted.windowStartDragging,
    windowToggleMaximize: hoisted.windowToggleMaximize,
  }),
}));

import { DOUBLE_PRESS_MS, useWindowDrag } from '../useWindowDrag';

let bar: HTMLDivElement;
let title: HTMLSpanElement;
let button: HTMLButtonElement;

/**
 * A press as the page sees it in the app. `detail` is what the browser counted:
 * usually 1 here, because the OS move loop took the first press's release.
 */
function press(target: Element, init: { detail?: number; x?: number; y?: number; button?: number } = {}) {
  const event = new MouseEvent('pointerdown', {
    bubbles: true,
    cancelable: true,
    button: init.button ?? 0,
    detail: init.detail ?? 1,
    screenX: init.x ?? 100,
    screenY: init.y ?? 10,
  });
  target.dispatchEvent(event);
  return event;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-11-17T10:00:00Z'));
  hoisted.windowStartDragging.mockClear();
  hoisted.windowToggleMaximize.mockClear();
  bar = document.createElement('div');
  bar.setAttribute('data-window-drag', '');
  title = document.createElement('span');
  title.textContent = 'Session title';
  button = document.createElement('button');
  bar.append(title, button);
  document.body.append(bar);
});

afterEach(() => {
  bar.remove();
  vi.useRealTimers();
});

describe('useWindowDrag', () => {
  it('drags on a press on empty space', () => {
    renderHook(() => useWindowDrag(true));
    press(bar);
    expect(hoisted.windowStartDragging).toHaveBeenCalledTimes(1);
    expect(hoisted.windowToggleMaximize).not.toHaveBeenCalled();
  });

  it('maximizes on a second press soon after, although the browser counted only one click each time', () => {
    renderHook(() => useWindowDrag(true));
    press(title);
    vi.advanceTimersByTime(200);
    const second = press(title, { x: 102, y: 11 });
    expect(hoisted.windowStartDragging).toHaveBeenCalledTimes(1);
    expect(hoisted.windowToggleMaximize).toHaveBeenCalledTimes(1);
    expect(second.defaultPrevented).toBe(true);
  });

  it('maximizes when the browser itself says the press is the second of a double click', () => {
    renderHook(() => useWindowDrag(true));
    press(bar);
    vi.advanceTimersByTime(DOUBLE_PRESS_MS + 100);
    press(bar, { detail: 2 });
    expect(hoisted.windowToggleMaximize).toHaveBeenCalledTimes(1);
  });

  it('a slow second press drags again', () => {
    renderHook(() => useWindowDrag(true));
    press(bar);
    vi.advanceTimersByTime(DOUBLE_PRESS_MS + 1);
    press(bar);
    expect(hoisted.windowStartDragging).toHaveBeenCalledTimes(2);
    expect(hoisted.windowToggleMaximize).not.toHaveBeenCalled();
  });

  it('a press where the window was dragged to is not a double click', () => {
    renderHook(() => useWindowDrag(true));
    press(bar, { x: 100, y: 10 });
    vi.advanceTimersByTime(300);
    press(bar, { x: 400, y: 200 });
    expect(hoisted.windowToggleMaximize).not.toHaveBeenCalled();
    expect(hoisted.windowStartDragging).toHaveBeenCalledTimes(2);
  });

  it('a third quick press drags rather than restoring at once', () => {
    renderHook(() => useWindowDrag(true));
    press(bar);
    press(bar);
    press(bar);
    expect(hoisted.windowToggleMaximize).toHaveBeenCalledTimes(1);
    expect(hoisted.windowStartDragging).toHaveBeenCalledTimes(2);
  });

  it('never drags or maximizes from a control, another button or outside the bar', () => {
    renderHook(() => useWindowDrag(true));
    press(button);
    press(button);
    press(bar, { button: 2 });
    press(document.body);
    press(document.body);
    expect(hoisted.windowStartDragging).not.toHaveBeenCalled();
    expect(hoisted.windowToggleMaximize).not.toHaveBeenCalled();
  });

  it('does nothing when the OS draws the frame', () => {
    renderHook(() => useWindowDrag(false));
    press(bar);
    press(bar);
    expect(hoisted.windowStartDragging).not.toHaveBeenCalled();
    expect(hoisted.windowToggleMaximize).not.toHaveBeenCalled();
  });
});
