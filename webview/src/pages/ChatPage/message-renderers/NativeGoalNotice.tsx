import { useTranslation } from '@/i18n';
import type { NativeGoal } from '@/types';

/** A turn the goal started: what it was told, as a quiet line rather than a message of the user's. */
export function GoalTurnNotice({ text }: { text: string }) {
  const { t } = useTranslation('chat');
  return (
    <details data-goal-turn className="my-2 text-sm text-text-secondary">
      <summary className="cursor-pointer">{t('goal.nextTurn')}</summary>
      <p className="m-0 mt-1 whitespace-pre-wrap break-words text-xs">{text}</p>
    </details>
  );
}

/** Where the transcript says what the chat's goal is and how it ended up. */
export function NativeGoalNotice({ goal }: { goal: NativeGoal }) {
  const { t } = useTranslation('chat');
  return (
    <div role="status" data-goal-notice className="my-2 rounded-lg border border-border-default/50 bg-surface-hover px-3 py-2 text-sm text-text-secondary">
      <p className="m-0"><span className="font-medium text-text-primary">{t(`goal.status.${goal.status}`)}</span>{' · '}{goal.objective}</p>
      {goal.reason && <p className="m-0 mt-1 text-xs">{goal.reason}</p>}
    </div>
  );
}
