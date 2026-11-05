import { useEffect, useState } from 'react';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { MessageType, type SessionParent } from '@/shared';

/** Who owns a child never changes, and several parts of a window ask at once: one request each. */
const known = new Map<string, Promise<SessionParent | null>>();

/**
 * The root chat of a built-in child session, or null for any other chat. A child opens as a chat of
 * its own, read-only: this is how the window knows it is looking at one.
 */
export function useSessionParent(sessionId: string | null | undefined, workingDir: string | null | undefined): SessionParent | null {
  return useSessionParentState(sessionId, workingDir).parent;
}

/**
 * [useSessionParent] plus whether the question has been answered yet: `settled` is false until the
 * core has said whether this chat is a child (or the question failed), so a caller that must send the
 * owning task with its first request can wait instead of sending it without.
 */
export function useSessionParentState(sessionId: string | null | undefined, workingDir: string | null | undefined): { parent: SessionParent | null; settled: boolean } {
  const bridge = useBridgeContextOrNull();
  const send = bridge?.send;
  const connected = bridge?.isConnected !== false;
  const [answer, setAnswer] = useState<{ key: string; parent: SessionParent | null } | null>(null);
  const key = sessionId && workingDir ? JSON.stringify([workingDir, sessionId]) : null;

  useEffect(() => {
    if (!key || !send || !connected) return;
    let alive = true;
    let asked = known.get(key);
    if (!asked) {
      asked = Promise.resolve(send<{ parent?: SessionParent | null }>(MessageType.GET_SESSION_PARENT, { workingDir, sessionId }))
        .then(response => response?.parent ?? null);
      known.set(key, asked);
      // Only an answer naming a parent is final: a new chat's id says nothing about later.
      void asked.then(parent => { if (!parent) known.delete(key); }, () => { known.delete(key); });
    }
    asked.then(parent => { if (alive) setAnswer({ key, parent }); }, (error) => {
      console.warn('[useSessionParent] GET_SESSION_PARENT failed', error);
      // Not knowing is treated as not a child, so a caller that waits is not held up for good.
      if (alive) setAnswer({ key, parent: null });
    });
    return () => { alive = false; };
  }, [key, send, connected, sessionId, workingDir]);

  return answer && answer.key === key ? { parent: answer.parent, settled: true } : { parent: null, settled: false };
}
