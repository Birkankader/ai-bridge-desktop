import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType } from '@/shared';

/** What the core pushes after a built-in chat's turn (`PROMPT_SUGGESTION`). */
interface PromptSuggestionPayload {
  sessionId?: string;
  runId?: string;
  suggestion?: string;
}

/**
 * The message the user may send next, as the core suggested it after a built-in chat's turn ended:
 * Claude Code's prompt suggestions. It is offered only while the composer is empty and nothing runs.
 * Typing dismisses it, as on the CLI, and so do a new turn and another chat; it is never sent by
 * itself: taking it only puts it in the box.
 */
export function usePromptSuggestion({ sessionId, busy, value }: {
  sessionId: string | null | undefined;
  busy: boolean;
  value: string;
}) {
  const { subscribe } = useBridgeContext();
  const [suggestion, setSuggestion] = useState<string | null>(null);
  const valueRef = useRef(value);
  valueRef.current = value;

  // Another chat starts without one. Kept apart from the subscription, which may be made again
  // without the chat changing.
  useEffect(() => {
    setSuggestion(null);
  }, [sessionId]);

  useEffect(() => {
    if (!sessionId) return;
    return subscribe(MessageType.PROMPT_SUGGESTION, (message) => {
      const payload = (message.payload ?? {}) as PromptSuggestionPayload;
      if (payload.sessionId !== sessionId) return;
      const text = typeof payload.suggestion === 'string' ? payload.suggestion.trim() : '';
      // What the user already started writing is theirs; a suggestion does not wait behind it.
      if (!text || valueRef.current !== '') return;
      setSuggestion(text);
    });
  }, [subscribe, sessionId]);

  useEffect(() => {
    if (value !== '') setSuggestion(null);
  }, [value]);

  useEffect(() => {
    if (busy) setSuggestion(null);
  }, [busy]);

  const dismiss = useCallback(() => setSuggestion(null), []);
  return { suggestion: !busy && value === '' ? suggestion : null, dismiss };
}
