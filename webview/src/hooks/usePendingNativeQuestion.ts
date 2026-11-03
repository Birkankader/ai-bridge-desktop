import { useCallback, useMemo } from 'react';
import type { PendingAskUserQuestion } from './usePendingAskUserQuestion';
import { usePendingToolRequests } from './usePendingToolRequests';

export type PendingNativeQuestion = Pick<PendingAskUserQuestion, 'toolUse' | 'controlRequestId'> & {
  /** Why the last answer did not reach the core. The question is still waiting. */
  error?: string;
};

const acceptsQuestion = (name: string) => name === 'ask_user';

/**
 * A question from the built-in agent's `ask_user`. It is a pending tool request like an approval, so
 * it comes back after a reload while its run is active, and the same question card answers it.
 */
export function usePendingNativeQuestion() {
  const { pending, answerQuestion, deny } = usePendingToolRequests(acceptsQuestion);

  const question = useMemo<PendingNativeQuestion | null>(() => {
    const questions = (pending?.nativePreview as { questions?: unknown } | undefined)?.questions;
    if (!pending || !Array.isArray(questions)) return null;
    return {
      controlRequestId: pending.controlRequestId,
      error: pending.error,
      toolUse: {
        type: 'tool_use',
        id: pending.toolUseId,
        name: pending.toolName,
        input: { questions },
      } as PendingAskUserQuestion['toolUse'],
    };
  }, [pending]);

  const id = pending?.controlRequestId;
  return {
    pending: question,
    answer: useCallback(async (answers: Record<string, string>) => {
      if (id) await answerQuestion(id, answers);
    }, [answerQuestion, id]),
    decline: useCallback(async () => {
      if (id) await deny(id);
    }, [deny, id]),
  };
}
