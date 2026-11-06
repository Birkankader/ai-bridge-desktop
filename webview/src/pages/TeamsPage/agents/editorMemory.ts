import type { NativeAgentDetail } from '@/shared';
import { createEditorMemory, resetEditorMemories, type KeptDraftOf } from '../editorMemory';
import type { AgentForm } from './agentRules';

/** What the agent editor keeps between two of its mounts: see `../editorMemory.ts`. */
export type KeptDraft = KeptDraftOf<AgentForm>;

/** The key of a new agent's draft: no agent name can be empty. */
export const NEW_AGENT_KEY = '';

const memory = createEditorMemory<AgentForm, NativeAgentDetail>();

export const { keepDraft, takeDraft, dropDraft, handOver, peekHandover, dropHandover } = memory;

/** For tests: forget everything (every editor's memory). */
export function resetEditorMemory(): void {
  resetEditorMemories();
}
