import type { NativeAgentDetail } from '@/shared';
import type { AgentForm } from './agentRules';

/**
 * What the agent editor keeps between two of its mounts, in this window only and never on disk.
 *
 * Drafts: an editor left with unsaved changes by a way that does not ask (a chat opened from the
 * rail, the palette) keeps them here, by agent, and the next editor of that agent offers them back
 * while the file is still the one they were made on. The tab row and Back ask first instead.
 *
 * Handover: a save that moves the editor to another path (a new agent's first save, a rename, a
 * copy) hands the saved agent and its note to the editor that opens there, so it neither asks the
 * core again nor loses the note.
 */
export interface KeptDraft {
  /** The digest of the file the changes were made on; null for a new agent. */
  base: string | null;
  form: AgentForm;
  /** The text mode's text, when the editor was in it. */
  raw: string | null;
}

/** The key of a new agent's draft: no agent name can be empty. */
export const NEW_AGENT_KEY = '';

const drafts = new Map<string, KeptDraft>();
const handovers = new Map<string, { detail: NativeAgentDetail; note: string }>();

export function keepDraft(key: string, draft: KeptDraft): void {
  drafts.set(key, draft);
}

/** The draft kept for [key] when it was made on [base]; it is taken either way. */
export function takeDraft(key: string, base: string | null): KeptDraft | null {
  const draft = drafts.get(key);
  drafts.delete(key);
  return draft && draft.base === base ? draft : null;
}

export function dropDraft(key: string): void {
  drafts.delete(key);
}

export function handOver(detail: NativeAgentDetail, note: string): void {
  handovers.set(detail.name, { detail, note });
}

/** Read without taking, so an initializer that runs twice reads the same; {@link dropHandover} takes it. */
export function peekHandover(name: string | null): { detail: NativeAgentDetail; note: string } | null {
  return name === null ? null : handovers.get(name) ?? null;
}

export function dropHandover(name: string | null): void {
  if (name !== null) handovers.delete(name);
}

/** For tests: forget everything. */
export function resetEditorMemory(): void {
  drafts.clear();
  handovers.clear();
}
