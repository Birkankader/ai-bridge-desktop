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
  isLoadingMore: boolean;
  onLoadMore: () => void;
  expandForMessage: (uuid: string) => void;
}) {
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
  }, [options.sessionId]);

  useEffect(() => {
    if (!target || options.sessionId !== target.sessionId) return;
    const element = document.querySelector<HTMLElement>(`[data-message-uuid="${CSS.escape(target.messageUuid)}"]`);
    if (element) {
      options.expandForMessage(target.messageUuid);
      cleanup.current?.();
      cleanup.current = revealMessageElement(element);
      clearPendingMessageTarget(target);
      setTarget(null);
      return;
    }
    if (!options.hasMore || options.isLoadingMore) return;
    // Request each cursor at most once. A failed/empty page never starts a retry
    // loop, and an in-flight page is owned by ChatPage's existing load guard.
    const cursor = options.messages[0]?.uuid;
    if (!cursor || requestedCursor.current === cursor) return;
    requestedCursor.current = cursor;
    options.onLoadMore();
  }, [target, options.sessionId, options.messages, options.hasMore, options.isLoadingMore, options.onLoadMore, options.expandForMessage]);
}
