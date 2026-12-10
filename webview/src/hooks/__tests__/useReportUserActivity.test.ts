import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';
import { MessageType } from '@/shared';
import { REPORT_INTERVAL_MS, useReportUserActivity } from '../useReportUserActivity';

/**
 * The window tells the core when the person uses it, so an automatic update install waits for a quiet
 * app: at most one REPORT_USER_ACTIVITY a minute, nothing for a window that only opened.
 */

const sendRaw = vi.fn((_type: string, _payload?: Record<string, unknown>) => true);
const reports = () => sendRaw.mock.calls.filter(([type]) => type === MessageType.REPORT_USER_ACTIVITY);

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date('2026-12-10T10:00:00Z'));
  sendRaw.mockClear();
});
afterEach(() => {
  vi.useRealTimers();
});

describe('useReportUserActivity', () => {
  it('sends nothing until the person acts, then reports the first use at once', () => {
    renderHook(() => useReportUserActivity(true, sendRaw));
    expect(sendRaw).not.toHaveBeenCalled();

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }));
    expect(reports()).toHaveLength(1);
    expect(sendRaw).toHaveBeenCalledWith(MessageType.REPORT_USER_ACTIVITY);
  });

  it('reports at most once a minute, whatever the person does in between', () => {
    renderHook(() => useReportUserActivity(true, sendRaw));
    window.dispatchEvent(new Event('pointerdown'));
    window.dispatchEvent(new Event('pointermove'));
    window.dispatchEvent(new Event('wheel'));
    expect(reports()).toHaveLength(1);

    vi.advanceTimersByTime(REPORT_INTERVAL_MS - 1);
    window.dispatchEvent(new Event('pointermove'));
    expect(reports()).toHaveLength(1);

    vi.advanceTimersByTime(1);
    window.dispatchEvent(new Event('touchstart'));
    expect(reports()).toHaveLength(2);
  });

  it('sends nothing while the bridge is not connected, or has no fire-and-forget send', () => {
    const { unmount } = renderHook(() => useReportUserActivity(false, sendRaw));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }));
    unmount();
    renderHook(() => useReportUserActivity(true, undefined));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }));
    expect(sendRaw).not.toHaveBeenCalled();
  });

  it('stops listening when the window goes away', () => {
    const { unmount } = renderHook(() => useReportUserActivity(true, sendRaw));
    unmount();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }));
    expect(sendRaw).not.toHaveBeenCalled();
  });
});
