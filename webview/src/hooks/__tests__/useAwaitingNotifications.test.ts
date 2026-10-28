import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook } from '@testing-library/react';
import { NotificationKind, SOUND_OFF } from '@/notifications';
import { FAVICON_DEFAULT, hasUnreadFavicon, restoreDefaultFavicon } from '../favicon';

const notifyMock = vi.fn();

vi.mock('@/notifications', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/notifications')>();
  return {
    ...actual,
    notify: (...args: unknown[]) => notifyMock(...args),
  };
});

import { useAwaitingNotifications } from '../useAwaitingNotifications';

function setHidden(hidden: boolean) {
  Object.defineProperty(document, 'hidden', {
    configurable: true,
    get: () => hidden,
  });
  // A window the user is looking at is visible AND has the focus; jsdom's own answer to hasFocus() is no.
  Object.defineProperty(document, 'hasFocus', {
    configurable: true,
    value: () => !hidden,
  });
}

let faviconLink: HTMLLinkElement;

beforeEach(() => {
  notifyMock.mockReset();
  setHidden(false);
  faviconLink = document.createElement('link');
  faviconLink.rel = 'icon';
  faviconLink.href = FAVICON_DEFAULT;
  document.head.appendChild(faviconLink);
});

afterEach(() => {
  setHidden(false);
  delete (document as unknown as { hasFocus?: unknown }).hasFocus;
  restoreDefaultFavicon();
  faviconLink.remove();
});

describe('useAwaitingNotifications', () => {
  it('does not notify when nothing is pending', () => {
    setHidden(true);
    renderHook(() =>
      useAwaitingNotifications('S', SOUND_OFF, {
        pendingPermission: false,
        pendingPlanApproval: false,
        pendingUserAnswer: false,
      }),
    );
    expect(notifyMock).not.toHaveBeenCalled();
  });

  it('fires AWAITING_PLAN_APPROVAL when a plan becomes pending while hidden', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, {
          pendingPermission: false,
          pendingPlanApproval: pending,
          pendingUserAnswer: false,
        }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(notifyMock).toHaveBeenCalledWith(
      NotificationKind.AWAITING_PLAN_APPROVAL,
      { sessionTitle: 'Session A' },
      SOUND_OFF,
    );
    expect(hasUnreadFavicon()).toBe(true);
  });

  it('does NOT fire AWAITING_PLAN_APPROVAL while tab is visible', () => {
    setHidden(false);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, {
          pendingPermission: false,
          pendingPlanApproval: pending,
          pendingUserAnswer: false,
        }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).not.toHaveBeenCalled();
  });

  it('fires AWAITING_PERMISSION when a permission becomes pending while hidden', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, { pendingPermission: pending, pendingPlanApproval: false, pendingUserAnswer: false }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(notifyMock).toHaveBeenCalledWith(
      NotificationKind.AWAITING_PERMISSION,
      { sessionTitle: 'Session A' },
      SOUND_OFF,
    );
    expect(hasUnreadFavicon()).toBe(true);
  });

  it('does NOT fire when the tab is visible', () => {
    setHidden(false);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, { pendingPermission: pending, pendingPlanApproval: false, pendingUserAnswer: false }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).not.toHaveBeenCalled();
    expect(hasUnreadFavicon()).toBe(false);
  });

  it('does NOT fire again while a permission stays pending', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, { pendingPermission: pending, pendingPlanApproval: false, pendingUserAnswer: false }),
      { initialProps: { pending: false } },
    );

    rerender({ pending: true });
    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).not.toHaveBeenCalled();
  });

  it('fires again after the pending state clears and a new one arrives', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, { pendingPermission: pending, pendingPlanApproval: false, pendingUserAnswer: false }),
      { initialProps: { pending: false } },
    );

    rerender({ pending: true });
    rerender({ pending: false });
    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).toHaveBeenCalledTimes(1);
  });

  it('passes the latest sessionTitle and sound selection', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ title, sound, pending }) =>
        useAwaitingNotifications(title, sound, { pendingPermission: pending, pendingPlanApproval: false, pendingUserAnswer: false }),
      { initialProps: { title: 'A', sound: SOUND_OFF as string, pending: false } },
    );

    rerender({ title: 'B', sound: 'Glass', pending: false });
    notifyMock.mockReset();
    rerender({ title: 'B', sound: 'Glass', pending: true });

    expect(notifyMock).toHaveBeenCalledWith(
      NotificationKind.AWAITING_PERMISSION,
      { sessionTitle: 'B' },
      'Glass',
    );
  });

  it('fires AWAITING_USER_INPUT when a user-question becomes pending while hidden', () => {
    setHidden(true);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, {
          pendingPermission: false,
          pendingPlanApproval: false,
          pendingUserAnswer: pending,
        }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).toHaveBeenCalledTimes(1);
    expect(notifyMock).toHaveBeenCalledWith(
      NotificationKind.AWAITING_USER_INPUT,
      { sessionTitle: 'Session A' },
      SOUND_OFF,
    );
    expect(hasUnreadFavicon()).toBe(true);
  });

  it('does NOT fire AWAITING_USER_INPUT while tab is visible', () => {
    setHidden(false);
    const { rerender } = renderHook(
      ({ pending }) =>
        useAwaitingNotifications('Session A', SOUND_OFF, {
          pendingPermission: false,
          pendingPlanApproval: false,
          pendingUserAnswer: pending,
        }),
      { initialProps: { pending: false } },
    );

    notifyMock.mockReset();
    rerender({ pending: true });

    expect(notifyMock).not.toHaveBeenCalled();
  });
});
