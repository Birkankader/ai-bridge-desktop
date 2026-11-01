import { useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import type { NativeGoal } from '@/types';

/** The latest state a native conversation recorded for its goal, or undefined when it has none. */
export function latestGoalOf(messages: readonly { nativeGoal?: NativeGoal }[]): NativeGoal | undefined {
  for (let index = messages.length - 1; index >= 0; index--) {
    const goal = messages[index].nativeGoal;
    if (goal) return goal;
  }
  return undefined;
}

/** A goal that still has something to say above the composer. An achieved one is in the transcript; `exhausted` comes only from older histories, when goals had a turn limit. */
const SHOWN: ReadonlySet<string> = new Set(['active', 'waiting', 'paused', 'exhausted']);

/** One line above the composer while the chat has a goal: the condition, its turns, and the controls. */
export function GoalStatusLine({ goal }: { goal: NativeGoal | undefined }) {
  const { t } = useTranslation('chat');
  const { send } = useBridge();
  const { currentSessionId, workingDirectory } = useSessionContext();
  const [error, setError] = useState('');
  if (!goal || !SHOWN.has(goal.status)) return null;
  const update = (status: 'paused' | 'active' | 'cleared') => {
    setError('');
    void Promise.resolve(send(MessageType.UPDATE_NATIVE_GOAL, { workingDir: workingDirectory, sessionId: currentSessionId, status }))
      .catch((caught: unknown) => setError(caught instanceof Error ? caught.message : String(caught)));
  };
  const buttonClass = 'shrink-0 rounded px-1.5 text-[0.923rem] text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
  return (
    <div data-goal-line className="py-1 text-[1.0385rem]">
      <div className="flex min-h-[28px] items-center gap-2 px-2 text-text-secondary">
        <span className="shrink-0 font-medium text-text-primary">{t(`goal.status.${goal.status}`)}</span>
        <span aria-hidden="true" className="shrink-0 text-text-tertiary">·</span>
        <span className="min-w-0 flex-1 truncate" title={goal.objective}>{goal.objective}</span>
        <span className="shrink-0 text-[0.923rem] text-text-tertiary">{t('goal.turns', { used: goal.turnsUsed })}</span>
        {(goal.status === 'active' || goal.status === 'waiting')
          && <button type="button" className={buttonClass} onClick={() => update('paused')}>{t('goal.pause')}</button>}
        {goal.status !== 'active'
          && <button type="button" className={buttonClass} onClick={() => update('active')}>{t('goal.resume')}</button>}
        <button type="button" className={buttonClass} onClick={() => update('cleared')}>{t('goal.clear')}</button>
      </div>
      {goal.reason && goal.status !== 'active' && <p className="m-0 px-2 text-[0.923rem] text-text-tertiary">{goal.reason}</p>}
      {error && <p role="alert" className="m-0 px-2 text-[0.923rem] text-state-error-fg">{error}</p>}
    </div>
  );
}
