import { useCallback } from 'react';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useWorkflowStateOrNull } from '@/contexts/WorkflowStateContext';
import { setBoardOpen } from './boardState';

/**
 * Shows what works in the background of this chat: the task board of a chat on the built-in agent,
 * the Background tasks panel of any other. Null where there is no chat to show it in. Every way
 * there goes through here, because that panel draws nothing in a built-in chat, so a link that
 * opened it there did nothing.
 */
export function useOpenChatTasks(): ((toolUseId?: string) => void) | null {
  const isNative = useNativeTasks()?.isNative ?? false;
  const openPanel = useWorkflowStateOrNull()?.openPanel;
  const chat = useSessionContextOrNull()?.currentSessionId ?? null;
  const open = useCallback((toolUseId?: string) => {
    if (isNative) setBoardOpen(true, chat);
    else openPanel?.(toolUseId);
  }, [isNative, chat, openPanel]);
  return isNative || openPanel ? open : null;
}
