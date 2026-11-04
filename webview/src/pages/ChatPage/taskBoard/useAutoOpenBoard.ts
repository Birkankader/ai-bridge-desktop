import { useEffect } from 'react';
import type { NativeTaskGroup } from '@/shared';
import { autoOpenBoard } from './boardState';

/**
 * Open the task board when work starts in [chat]: a run's first delegated task, while the run is
 * live. Once a run, and never in a chat where the user closed it; an old chat whose tasks finished
 * long ago stays as it was.
 */
export function useAutoOpenBoard(chat: string | null | undefined, group: NativeTaskGroup | null | undefined): void {
  const run = group?.rootRunId;
  const live = !!group?.tasks.length && ['running', 'waiting'].includes(group.status);
  useEffect(() => {
    if (chat && run && live) autoOpenBoard(chat, run);
  }, [chat, run, live]);
}
