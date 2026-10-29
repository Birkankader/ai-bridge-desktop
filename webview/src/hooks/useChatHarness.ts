import { createContext, useContext } from 'react';
import { DEFAULT_HARNESS, HARNESS_LABELS, isHarnessId, type HarnessId } from '@/shared';

/**
 * The harness of the chat on screen. The chat page provides it; anything
 * rendered outside a chat (or in a test) sees Claude Code.
 */
export const ChatHarnessContext = createContext<HarnessId>(DEFAULT_HARNESS);

export function useChatHarness(): HarnessId {
  return useContext(ChatHarnessContext);
}

/**
 * A conversation keeps the harness it started on, so a listed session answers
 * for itself (no `harness` means Claude Code); a chat with no transcript yet
 * starts on the configured harness.
 */
export function resolveChatHarness(currentSession: { harness?: HarnessId } | null | undefined, configured: unknown, loadedHarness?: unknown): HarnessId {
  if (isHarnessId(loadedHarness)) return loadedHarness;
  if (currentSession) return currentSession.harness ?? 'claude';
  return isHarnessId(configured) ? configured : DEFAULT_HARNESS;
}

/** The name the chat gives its agent: "Claude" for Claude Code, as before; the product name otherwise. */
export function agentName(harness: HarnessId): string {
  return harness === 'claude' ? 'Claude' : HARNESS_LABELS[harness];
}
