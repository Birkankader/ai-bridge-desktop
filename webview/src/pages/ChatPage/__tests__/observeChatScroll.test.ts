import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { observeChatScroll } from '../observeChatScroll';

let frames: Map<number, FrameRequestCallback>;
let resize: { callback: ResizeObserverCallback; observe: ReturnType<typeof vi.fn>; unobserve: ReturnType<typeof vi.fn>; disconnect: ReturnType<typeof vi.fn> };
let hidden = false;

function flushFrame() {
  const pending = [...frames.values()];
  frames.clear();
  pending.forEach(callback => callback(0));
}

beforeEach(() => {
  frames = new Map();
  hidden = false;
  let id = 0;
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    frames.set(++id, callback);
    return id;
  });
  vi.stubGlobal('cancelAnimationFrame', (frame: number) => frames.delete(frame));
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden);
  // A constructor that returns its own object: `new ResizeObserver(cb)` yields `resize`.
  vi.stubGlobal('ResizeObserver', function (callback: ResizeObserverCallback) {
    resize = { callback, observe: vi.fn(), unobserve: vi.fn(), disconnect: vi.fn() };
    return resize;
  });
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('observeChatScroll', () => {
  it('measures once on mount and schedules no frames while idle', () => {
    const measure = vi.fn();
    const observer = observeChatScroll(document.createElement('div'), measure);
    flushFrame();
    expect(measure).toHaveBeenCalledTimes(1);
    expect(frames.size).toBe(0);
    flushFrame();
    expect(measure).toHaveBeenCalledTimes(1);
    observer.dispose();
  });

  it('coalesces content growth, streaming commits and scroll events into one measurement', () => {
    const root = document.createElement('div');
    const transcript = document.createElement('div');
    root.append(transcript);
    const measure = vi.fn();
    const observer = observeChatScroll(root, measure);
    flushFrame();
    expect(resize.observe).toHaveBeenCalledWith(root);
    expect(resize.observe).toHaveBeenCalledWith(transcript);
    resize.callback([], resize as unknown as ResizeObserver);
    root.dispatchEvent(new Event('scroll'));
    observer.schedule();
    observer.schedule();
    expect(frames.size).toBe(1);
    flushFrame();
    expect(measure).toHaveBeenCalledTimes(2);
    expect(frames.size).toBe(0);
    observer.dispose();
  });

  it('tracks replacement message areas after empty-state or session changes', async () => {
    const root = document.createElement('div');
    const empty = document.createElement('div');
    const transcript = document.createElement('div');
    root.append(empty);
    const observer = observeChatScroll(root, vi.fn());
    flushFrame();
    root.replaceChildren(transcript);
    await Promise.resolve();
    expect(resize.unobserve).toHaveBeenCalledWith(empty);
    expect(resize.observe).toHaveBeenCalledWith(transcript);
    expect(frames.size).toBe(1);
    observer.dispose();
  });

  it('cancels work while hidden and catches up once the document becomes visible', () => {
    const root = document.createElement('div');
    const measure = vi.fn();
    const observer = observeChatScroll(root, measure);
    hidden = true;
    document.dispatchEvent(new Event('visibilitychange'));
    expect(frames.size).toBe(0);
    root.dispatchEvent(new Event('scroll'));
    resize.callback([], resize as unknown as ResizeObserver);
    expect(frames.size).toBe(0);
    hidden = false;
    document.dispatchEvent(new Event('visibilitychange'));
    flushFrame();
    expect(measure).toHaveBeenCalledTimes(1);
    observer.dispose();
  });

  it('disconnects observers, listeners and queued callbacks on disposal', () => {
    const root = document.createElement('div');
    const measure = vi.fn();
    const observer = observeChatScroll(root, measure);
    observer.dispose();
    root.dispatchEvent(new Event('scroll'));
    document.dispatchEvent(new Event('visibilitychange'));
    observer.schedule();
    flushFrame();
    expect(measure).not.toHaveBeenCalled();
    expect(resize.disconnect).toHaveBeenCalledOnce();
    expect(frames.size).toBe(0);
  });
});
