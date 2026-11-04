import { useCallback, useMemo } from 'react';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import { DockItemId } from '@/types/settings';
import { openRuntimeResources } from '../RuntimeResourcesDockButton';
import { openMcpServers } from '../McpServersButton';
import { togglePanel } from '../../panels/panelState';
import { requestNativeChatExport, requestNativeChatImport } from '../NativeChatTransferButtons';
import { toggleBoard } from '../../taskBoard/boardState';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';

/**
 * One `activate` per dock item, so the dock icon and the ⋮ menu row trigger the
 * exact same thing. Keeping them here — rather than duplicating a click handler
 * in each view — is what makes "wherever you click it, it behaves the same" a
 * structural property instead of a convention someone has to remember. The
 * record is total, so an item added to {@link DockItemId} without an action does
 * not compile.
 *
 * Panel items (scheduled messages, background tasks) TOGGLE, matching what their
 * icons have always done: clicking an open panel's icon closes it.
 */
export type DockItemActions = Record<DockItemId, () => void>;

export function useDockItemActions(): DockItemActions {
  const workflows = useWorkflowState();
  const scheduled = useScheduledMessages();
  const currentSessionId = useSessionContextOrNull()?.currentSessionId ?? null;

  const native = useNativeTasks();
  const isNative = native?.isNative ?? false;
  // A built-in chat's background tasks are its task board.
  const toggleWorkflows = useCallback(() => {
    if (isNative) toggleBoard(currentSessionId);
    else if (workflows.panelOpen) workflows.closePanel();
    else workflows.openPanel();
  }, [workflows, isNative, currentSessionId]);

  const toggleScheduled = useCallback(() => {
    if (scheduled.panelOpen) scheduled.closePanel();
    else scheduled.openPanel();
  }, [scheduled]);

  return useMemo(
    () => ({
      [DockItemId.BACKGROUND_TASKS]: toggleWorkflows,
      [DockItemId.SCHEDULED_MESSAGES]: toggleScheduled,
      [DockItemId.RUNTIME_RESOURCES]: openRuntimeResources,
      [DockItemId.MCP_SERVERS]: openMcpServers,
      [DockItemId.TERMINAL]: () => togglePanel('terminal'),
      [DockItemId.FILES]: () => togglePanel('files'),
      [DockItemId.GIT]: () => togglePanel('git'),
      [DockItemId.PREVIEW]: () => togglePanel('preview'),
      [DockItemId.EXPORT_NATIVE_CHAT]: requestNativeChatExport,
      [DockItemId.IMPORT_NATIVE_CHAT]: requestNativeChatImport,
      [DockItemId.TASK_BOARD]: () => toggleBoard(currentSessionId),
    }),
    [toggleWorkflows, toggleScheduled, currentSessionId],
  );
}
