import { i18n } from '@/i18n';
import type { RuntimeTask, RuntimeTaskState } from '@/shared';
import type { NativeGoal } from '@/types';
import { latestGoalOf } from '@/pages/ChatPage/GoalStatusLine';
import type { CommandPaletteServices, RunningWork } from './types';

/** True while a question asked by an earlier clear is still on screen: a second request is ignored. */
let asking = false;

/** The states of a task that has left the queue and not yet ended. */
const UNDER_WAY: ReadonlySet<RuntimeTaskState> = new Set(['starting', 'running', 'waiting', 'resuming', 'stopping']);

/** What the chat on screen is doing, from the chat stream and the count of its running child tasks. */
export function runningWorkOf(chat: {
  isStreaming: boolean;
  isBusy: boolean;
  runtimeTask: RuntimeTask | null;
  pendingTasks: readonly RuntimeTask[];
  messages: readonly { nativeGoal?: NativeGoal }[];
}, children: number): RunningWork {
  const goal = latestGoalOf(chat.messages);
  return {
    busy: chat.isBusy,
    replying: chat.isStreaming || (chat.runtimeTask !== null && UNDER_WAY.has(chat.runtimeTask.state)),
    // As the queue bar counts them: a child task's own turn is not a message of this chat.
    queued: chat.pendingTasks.filter(task => !task.native?.nativeTaskId).length,
    children,
    goal: goal?.status === 'active' || goal?.status === 'waiting',
  };
}

/** Whether clearing now would stop something the chat is doing. */
export function isWorking(work: RunningWork): boolean {
  return work.busy || work.replying || work.queued > 0 || work.children > 0 || work.goal;
}

/** The question's text: the lead, then only the clauses that apply, then what stays. */
export function clearConfirmMessage(work: RunningWork): string {
  const t = (key: string, options?: Record<string, unknown>) => i18n.t(`commandPalette:clearConfirm.${key}`, options);
  return [
    t('lead'),
    ...(work.replying ? [t('reply')] : []),
    ...(work.children > 0 ? [t('children', { count: work.children })] : []),
    ...(work.queued > 0 ? [t('queued', { count: work.queued })] : []),
    ...(work.goal ? [t('goal')] : []),
    t('kept'),
  ].join(' ');
}

/**
 * Start a new chat in this window: `/clear`, its shortcut and the palette's Clear conversation.
 * A chat that is idle is left at once, as before. One that is still working asks first, since
 * leaving it stops the reply, cancels its child tasks and its queued messages (a Stop does both)
 * and pauses its goal, which would otherwise start another turn in the chat left behind.
 */
export async function clearConversation(services: CommandPaletteServices): Promise<void> {
  if (asking) return;
  if (isWorking(services.chatStream.runningWork)) {
    asking = true;
    let approved: boolean;
    try {
      approved = await services.ui.confirm({
        title: i18n.t('commandPalette:clearConfirm.title'),
        message: clearConfirmMessage(services.chatStream.runningWork),
        confirmLabel: i18n.t('commandPalette:clearConfirm.confirm'),
        variant: 'danger',
      });
    } finally {
      asking = false;
    }
    if (!approved) return;
    // The turn may have ended while the question was open: only what still runs is stopped.
    const now = services.chatStream.runningWork;
    if (now.goal) services.chatStream.pauseGoal();
    if (now.busy || now.replying || now.queued > 0 || now.children > 0) services.chatStream.stop();
  }
  services.chatStream.resetForSessionSwitch();
  services.session.resetToNewSession();
}
