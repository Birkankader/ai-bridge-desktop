import { useState } from 'react';
import type { LoadedMessageDto } from '@/types';
import { insertMessage, patchMessage } from './messageList';
import type { ChatStreamSetters } from './state';
import { createLatestRefs, createStreamRefs, type LatestRefs, type StreamRefs } from './streamRefs';
import type { ApiRetryStatus, ChatStreamBridge } from './types';

/**
 * What one mounted useChatStream shares between its event handlers and its
 * actions: the synchronous stream refs, the latest options, and the React state
 * setters. Created on the first render and never replaced, so every function
 * that takes it can be wrapped in `useCallback(..., [rt])` and stay stable.
 */
export interface ChatStreamRuntime {
  refs: StreamRefs;
  latest: LatestRefs;
  set: ChatStreamSetters;
}

export function createChatStreamRuntime(set: ChatStreamSetters, send: ChatStreamBridge['send']): ChatStreamRuntime {
  return { refs: createStreamRefs(), latest: createLatestRefs(send), set };
}

/** This hook instance's runtime. `set` must be the setters of the same render. */
export function useChatStreamRuntime(set: ChatStreamSetters, send: ChatStreamBridge['send']): ChatStreamRuntime {
  const [rt] = useState(() => createChatStreamRuntime(set, send));
  return rt;
}

/** Show the CLI's API retry, or with null hide it. A no-op when nothing changes. */
export function showApiRetry(rt: ChatStreamRuntime, next: ApiRetryStatus | null): void {
  const { apiRetryRef } = rt.refs;
  if (apiRetryRef.current === next) return;
  apiRetryRef.current = next;
  rt.set.setApiRetry(next);
}

/** Append a new message, inserting by timestamp order (see {@link insertMessage}). */
export function appendMessage(rt: ChatStreamRuntime, message: LoadedMessageDto, atEnd = false): void {
  rt.set.setMessages(prev => insertMessage(prev, message, atEnd));
}

/** Update an existing message */
export function updateMessage(rt: ChatStreamRuntime, id: string, updates: Partial<LoadedMessageDto>): void {
  rt.set.setMessages(prev => patchMessage(prev, id, updates));
}
