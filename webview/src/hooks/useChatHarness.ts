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
 * for itself. A session recorded before runtimes were named is a Claude Code
 * chat, so it stays one; that is history, not the clean-install default. A chat
 * with no transcript yet starts on the configured harness — the effective value
 * the core sent (a clean install gets the built-in agent; a settings file that
 * predates the key keeps Claude Code). `DEFAULT_HARNESS` is only the value
 * before the first settings answer.
 */
export function resolveChatHarness(currentSession: { harness?: HarnessId } | null | undefined, configured: unknown, loadedHarness?: unknown): HarnessId {
  if (isHarnessId(loadedHarness)) return loadedHarness;
  if (currentSession) return currentSession.harness ?? 'claude';
  return isHarnessId(configured) ? configured : DEFAULT_HARNESS;
}

/**
 * The product name of a listed chat's agent, only when a new chat would start on
 * another one: the chat keeps its agent, so the difference is worth a word. A chat
 * recorded before runtimes were named is a Claude Code chat. Says nothing before the
 * first settings answer, when what a new chat would start on is not known yet.
 */
export function otherAgentLabel(session: { harness?: HarnessId }, configured: unknown): string | undefined {
  if (!isHarnessId(configured)) return undefined;
  const agent = session.harness ?? 'claude';
  return agent === configured ? undefined : HARNESS_LABELS[agent];
}

/** The name the chat gives its agent: "Claude" for Claude Code, as before; the product name otherwise. */
export function agentName(harness: HarnessId): string {
  return harness === 'claude' ? 'Claude' : HARNESS_LABELS[harness];
}
