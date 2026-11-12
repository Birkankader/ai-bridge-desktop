import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render } from '@testing-library/react';
import { useRef } from 'react';
import { MessageType } from '@/shared';
import { placeOf, usePreviewPlacement } from '../previewPlacement';

const rect = (left: number, top: number, width: number, height: number) =>
  ({ left, top, width, height, right: left + width, bottom: top + height, x: left, y: top, toJSON: () => ({}) }) as DOMRect;

/** The box a preview is laid over, measured as the test says. */
function viewportAt(box: DOMRect) {
  const element = document.createElement('div');
  document.body.appendChild(element);
  element.getBoundingClientRect = () => box;
  return element;
}

let rootWidth = 1280;
const rootRect = document.documentElement.getBoundingClientRect.bind(document.documentElement);
type WithHitTest = { elementFromPoint?: (x: number, y: number) => Element | null };

beforeEach(() => {
  rootWidth = 1280;
  Object.defineProperty(window, 'innerWidth', { configurable: true, value: 1280 });
  Object.defineProperty(window, 'innerHeight', { configurable: true, value: 820 });
  document.documentElement.getBoundingClientRect = () => rect(0, 0, rootWidth, 820);
});

afterEach(() => {
  document.documentElement.getBoundingClientRect = rootRect;
  delete (document as WithHitTest).elementFromPoint;
  document.body.innerHTML = '';
  vi.useRealTimers();
});

describe('where the preview goes', () => {
  it('is the viewport, in whole pixels of the window', () => {
    expect(placeOf(viewportAt(rect(880.4, 96.2, 399.6, 700)))).toEqual({ x: 880, y: 96, width: 400, height: 700 });
  });

  it('is nowhere while the viewport has no area, is outside the window or is not in the page', () => {
    expect(placeOf(null)).toBeNull();
    expect(placeOf(viewportAt(rect(0, 0, 0, 0)))).toBeNull();
    expect(placeOf(viewportAt(rect(1300, 96, 400, 700)))).toBeNull();
    const detached = document.createElement('div');
    detached.getBoundingClientRect = () => rect(10, 10, 100, 100);
    expect(placeOf(detached)).toBeNull();
  });

  it('is nowhere while something of the app is drawn over the viewport, and comes back after it', () => {
    const viewport = viewportAt(rect(880, 96, 400, 700));
    const inside = document.createElement('p');
    viewport.appendChild(inside);
    const menu = document.createElement('div');
    document.body.appendChild(menu);
    // A menu over one corner only is enough: the page would be drawn over it.
    (document as WithHitTest).elementFromPoint = (x, y) => (x > 1200 && y < 200 ? menu : inside);
    expect(placeOf(viewport)).toBeNull();
    (document as WithHitTest).elementFromPoint = () => inside;
    expect(placeOf(viewport)).not.toBeNull();
    (document as WithHitTest).elementFromPoint = () => viewport;
    expect(placeOf(viewport)).not.toBeNull();
  });

  it('counts in the window\'s pixels when the page is zoomed and reports its own', () => {
    // At 200% an engine that measures in the page's units sees a root half as wide as the window.
    rootWidth = 640;
    expect(placeOf(viewportAt(rect(440, 48, 200, 350)))).toEqual({ x: 880, y: 96, width: 400, height: 700 });
  });
});

describe('the panel keeps its preview in place', () => {
  function Panel({ active, send, box }: { active: boolean; send: (type: MessageType, payload?: Record<string, unknown>) => Promise<unknown>; box: { current: DOMRect } }) {
    const viewport = useRef<HTMLDivElement | null>(null);
    usePreviewPlacement(viewport, active, send);
    return <div ref={(element) => {
      viewport.current = element;
      if (element) element.getBoundingClientRect = () => box.current;
    }} />;
  }

  it('says where the viewport is, again when it moves, and hides the preview when the panel goes', () => {
    vi.useFakeTimers();
    const send = vi.fn(async () => ({ status: 'ok' }));
    const box = { current: rect(880, 96, 400, 700) };
    const { rerender, unmount } = render(<Panel active send={send} box={box} />);
    expect(send.mock.calls).toEqual([[MessageType.SET_PREVIEW_BOUNDS, { x: 880, y: 96, width: 400, height: 700 }]]);

    // Looked at again and nothing moved: nothing is sent.
    act(() => { vi.advanceTimersByTime(1000); });
    expect(send).toHaveBeenCalledTimes(1);

    box.current = rect(780, 96, 500, 700);
    act(() => { vi.advanceTimersByTime(250); });
    expect(send.mock.calls[1]).toEqual([MessageType.SET_PREVIEW_BOUNDS, { x: 780, y: 96, width: 500, height: 700 }]);

    // A new `send` (a new render) neither hides the preview nor sends its place again.
    rerender(<Panel active send={vi.fn(async () => ({}))} box={box} />);
    expect(send).toHaveBeenCalledTimes(2);

    rerender(<Panel active={false} send={send} box={box} />);
    expect(send.mock.calls[2]).toEqual([MessageType.SET_PREVIEW_BOUNDS, { hidden: true }]);
    unmount();
    expect(send).toHaveBeenCalledTimes(3);
  });

  it('sends nothing while there is no place to tell, and hides the preview during a resize drag', () => {
    vi.useFakeTimers();
    const send = vi.fn(async () => ({ status: 'ok' }));
    const box = { current: rect(0, 0, 0, 0) };
    render(<Panel active send={send} box={box} />);
    act(() => { vi.advanceTimersByTime(1000); });
    expect(send).not.toHaveBeenCalled();

    box.current = rect(880, 96, 400, 700);
    act(() => { vi.advanceTimersByTime(250); });
    expect(send).toHaveBeenCalledTimes(1);

    // The pointer over another web view no longer reaches this page, so a drag would stop there.
    const grip = document.createElement('div');
    grip.style.cursor = 'col-resize';
    document.body.appendChild(grip);
    act(() => {
      grip.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      vi.advanceTimersByTime(250);
    });
    expect(send.mock.calls[1]).toEqual([MessageType.SET_PREVIEW_BOUNDS, { hidden: true }]);
    act(() => {
      window.dispatchEvent(new Event('pointerup'));
      vi.advanceTimersByTime(250);
    });
    expect(send.mock.calls[2]).toEqual([MessageType.SET_PREVIEW_BOUNDS, { x: 880, y: 96, width: 400, height: 700 }]);
  });
});
