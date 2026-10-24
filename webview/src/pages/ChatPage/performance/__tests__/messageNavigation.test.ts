import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { revealMessageElement } from '../messageNavigation';

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => setTimeout(() => callback(0), 16));
  vi.stubGlobal('cancelAnimationFrame', (id: number) => clearTimeout(id));
});
afterEach(() => {
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('message navigation', () => {
  it('wakes focus before positioning and removes the temporary highlight', () => {
    const element = document.createElement('div');
    element.tabIndex = -1;
    element.scrollIntoView = vi.fn();
    document.body.append(element);
    const stop = revealMessageElement(element);
    vi.advanceTimersByTime(16);
    expect(document.activeElement).toBe(element);
    expect(element.scrollIntoView).not.toHaveBeenCalled();
    vi.advanceTimersByTime(16);
    expect(element.scrollIntoView).toHaveBeenCalledWith({ block: 'center', behavior: 'auto' });
    expect(element.dataset.messageHighlight).toBe('true');
    vi.advanceTimersByTime(1800);
    expect(element.dataset.messageHighlight).toBeUndefined();
    stop();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('puts the target back while the messages around it wake up and change height', () => {
    const element = document.createElement('div');
    let top = 300;
    element.getBoundingClientRect = () => ({ top }) as DOMRect;
    element.scrollIntoView = vi.fn(() => { top = 300; });
    document.body.append(element);
    const stop = revealMessageElement(element);
    vi.advanceTimersByTime(32);
    expect(element.scrollIntoView).toHaveBeenCalledTimes(1);

    top = 1200; // a reply above it rendered taller than its placeholder
    vi.advanceTimersByTime(16);
    expect(element.scrollIntoView).toHaveBeenCalledTimes(2);

    vi.advanceTimersByTime(1000);
    top = 1500; // long after the jump: the user's own scrolling, left alone
    vi.advanceTimersByTime(100);
    expect(element.scrollIntoView).toHaveBeenCalledTimes(2);
    stop();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('stops holding the target as soon as the user scrolls', () => {
    const element = document.createElement('div');
    let top = 300;
    element.getBoundingClientRect = () => ({ top }) as DOMRect;
    element.scrollIntoView = vi.fn(() => { top = 300; });
    document.body.append(element);
    const stop = revealMessageElement(element);
    vi.advanceTimersByTime(32);
    window.dispatchEvent(new Event('wheel'));
    top = 900;
    vi.advanceTimersByTime(100);
    expect(element.scrollIntoView).toHaveBeenCalledTimes(1);
    stop();
  });

  it('cancels a pending jump when its session closes or a newer target replaces it', () => {
    const element = document.createElement('div');
    element.scrollIntoView = vi.fn();
    document.body.append(element);
    const stop = revealMessageElement(element);
    stop();
    vi.runAllTimers();
    expect(element.scrollIntoView).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });
});
