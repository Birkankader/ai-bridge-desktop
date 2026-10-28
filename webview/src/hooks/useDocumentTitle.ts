import { useEffect, useRef } from 'react';
import {
  NotificationKind,
  isUserAway,
  notify,
  type SoundSelection,
} from '@/notifications';
import { APP_NAME } from '@/config/app';
import {
  hasUnreadFavicon,
  restoreDefaultFavicon,
  setUnreadFavicon,
} from './favicon';

/**
 * Hook to update the document title based on the current session and streaming state.
 *
 * Also swaps the favicon to an unread variant when streaming ends
 * while the window is away, and restores it when the window becomes visible. In
 * the same condition, fires an OS desktop notification. When the stream ends with
 * an error, fires STREAM_ERROR instead of SESSION_COMPLETE so the user can tell at
 * a glance whether the response succeeded.
 *
 * @param title - The current session title, or null while loading / on reset session.
 * @param isResetSession - True when the current URL is /sessions/new (currentSessionId === null),
 *   meaning this is a confirmed reset session with no active conversation. In this case, even
 *   when title is null, document.title is explicitly set to APP_NAME. When false and title is
 *   null, the cached title is preserved (mid-load protection: avoids flashing "Claude Code"
 *   while the real title restores).
 * @param isStreaming - Whether a Claude response is currently streaming.
 * @param soundSelection - The user's notification-sound preference (see `useNotificationSound`).
 * @param error - The current stream error (or null) from `useChatStreamContext`.
 */
export function useDocumentTitle(
  title: string | null,
  isResetSession: boolean,
  isStreaming: boolean,
  soundSelection: SoundSelection,
  error: Error | null,
) {
  const wasStreamingRef = useRef(false);

  // Keep latest values in refs so the streaming-end effect always sees them
  // without rebinding on every render.
  const titleRef = useRef(title);
  const soundSelectionRef = useRef(soundSelection);
  const errorRef = useRef(error);
  useEffect(() => {
    titleRef.current = title;
  }, [title]);
  useEffect(() => {
    soundSelectionRef.current = soundSelection;
  }, [soundSelection]);
  useEffect(() => {
    errorRef.current = error;
  }, [error]);

  useEffect(() => {
    // Push the session title to the window.
    // - title present: always reflect it.
    // - title null + isResetSession=true (/sessions/new): confirmed reset session,
    //   explicitly set APP_NAME (fixes "/clear" leaving stale title — bug 2).
    // - title null + isResetSession=false: session is still loading mid-navigation;
    //   do NOT touch document.title to preserve the cached title
    //   (avoids "Claude Code" flash mid-load).
    if (title) {
      document.title = title;
    } else if (isResetSession) {
      document.title = APP_NAME;
    }
  }, [title, isResetSession]);

  // Detect streaming end while the user is away (window hidden or unfocused) → show unread favicon + desktop notification
  useEffect(() => {
    if (!isStreaming && wasStreamingRef.current && isUserAway()) {
      setUnreadFavicon();
      notify(
        errorRef.current ? NotificationKind.STREAM_ERROR : NotificationKind.SESSION_COMPLETE,
        { sessionTitle: titleRef.current },
        soundSelectionRef.current,
      );
    }
    wasStreamingRef.current = isStreaming;
  }, [isStreaming]);

  // Restore favicon when tab becomes visible. Reads the current favicon
  // from the DOM rather than a ref so that any code path that sets the
  // unread state (e.g. useAwaitingNotifications) is correctly cleared.
  useEffect(() => {
    const onVisibilityChange = () => {
      if (!document.hidden && hasUnreadFavicon()) {
        restoreDefaultFavicon();
      }
    };
    document.addEventListener('visibilitychange', onVisibilityChange);
    return () => document.removeEventListener('visibilitychange', onVisibilityChange);
  }, []);
}
