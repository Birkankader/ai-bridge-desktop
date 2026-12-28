import { ArrowRightIcon } from '@heroicons/react/24/outline';
import type { RunningSession } from '@/components/AppShell/useRunningSessions';
import { NEXT_WAITING_EVENT, waitingChats } from '@/components/AppShell/waitingChats';
import { useTranslation } from '@/i18n';
import { useShortcutLabel } from '@/shortcuts/registry';

/**
 * The way to the chats that wait for the user, there only while one other than the chat on screen
 * does. The rail opens the chat: it knows where each one lives, and it answers the key too.
 */
export function YourTurnButton({ running, onScreen, compact }: {
  running: ReadonlyMap<string, RunningSession>;
  onScreen: string | null;
  compact: boolean;
}) {
  const { t } = useTranslation('shell');
  const count = waitingChats(running).filter((id) => id !== onScreen).length;
  const key = useShortcutLabel('next-waiting');
  if (count === 0) return null;
  return (
    <button
      type="button"
      data-your-turn
      data-words
      aria-label={t('yourTurn.label', { count })}
      title={`${t('yourTurn.hint')} (${key})`}
      onClick={() => window.dispatchEvent(new Event(NEXT_WAITING_EVENT))}
      className="inline-flex h-7 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-[7px] border border-state-warning-fg/45 px-2.5 text-label font-medium text-state-warning-fg hover:bg-surface-hover"
    >
      <ArrowRightIcon className="h-3.5 w-3.5 rtl:-scale-x-100" aria-hidden="true" />
      {!compact && t('yourTurn.title')}
      <span className="tabular-nums">{count}</span>
    </button>
  );
}
