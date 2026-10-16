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
