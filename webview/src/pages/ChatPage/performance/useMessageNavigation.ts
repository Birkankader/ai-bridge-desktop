import { useEffect, useRef, useState } from 'react';
import type { LoadedMessageDto } from '@/types';
import {
  CHAT_NAVIGATE_TO_MESSAGE_EVENT, getPendingMessageTarget, clearPendingMessageTarget,
  revealMessageElement, type MessageNavigationTarget,
} from './messageNavigation';

export function useMessageNavigation(options: {
  sessionId: string | null;
  messages: LoadedMessageDto[];
  hasMore: boolean;
  /** Where the next older page starts. The first row cannot say: a built-in chat's journal row stays first. */
  oldestLoadedUuid: string | null;
  isLoadingMore: boolean;
  onLoadMore: () => void;
  expandForMessage: (uuid: string) => void;
}) {
  const { sessionId, messages, hasMore, oldestLoadedUuid, isLoadingMore, onLoadMore, expandForMessage } = options;
  const [target, setTarget] = useState<MessageNavigationTarget | null>(getPendingMessageTarget);
  const cleanup = useRef<(() => void) | undefined>();
  const requestedCursor = useRef<string | null>(null);

  useEffect(() => {
    const onTarget = (event: Event) => {
      const detail = (event as CustomEvent<MessageNavigationTarget>).detail;
      if (!detail || typeof detail.sessionId !== 'string' || typeof detail.messageUuid !== 'string') return;
      cleanup.current?.();
      requestedCursor.current = null;
      setTarget(detail);
    };
    window.addEventListener(CHAT_NAVIGATE_TO_MESSAGE_EVENT, onTarget);
    return () => {
      window.removeEventListener(CHAT_NAVIGATE_TO_MESSAGE_EVENT, onTarget);
      cleanup.current?.();
    };
  }, []);

  useEffect(() => {
    requestedCursor.current = null;
    return () => cleanup.current?.();
  }, [sessionId]);

  useEffect(() => {
    if (!target || sessionId !== target.sessionId) return;
    const element = document.querySelector<HTMLElement>(`[data-message-uuid="${CSS.escape(target.messageUuid)}"]`);
    if (element) {
      expandForMessage(target.messageUuid);
      cleanup.current?.();
      cleanup.current = revealMessageElement(element);
      clearPendingMessageTarget(target);
      setTarget(null);
      return;
    }
    if (!hasMore || isLoadingMore) return;
    // Request each cursor at most once. A failed/empty page never starts a retry
    // loop, and an in-flight page is owned by ChatPage's existing load guard.
    if (!oldestLoadedUuid || requestedCursor.current === oldestLoadedUuid) return;
    requestedCursor.current = oldestLoadedUuid;
    onLoadMore();
    // `messages` is what brings a target's row: each new page is looked through again.
  }, [target, sessionId, messages, hasMore, oldestLoadedUuid, isLoadingMore, onLoadMore, expandForMessage]);
}
