import { useCallback, useMemo } from 'react';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import { DockItemId } from '@/types/settings';
import { openRuntimeResources } from '../RuntimeResourcesDockButton';
import { openMcpServers } from '../McpServersButton';
import { togglePanel } from '../../panels/panelState';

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

  const toggleWorkflows = useCallback(() => {
    if (workflows.panelOpen) workflows.closePanel();
    else workflows.openPanel();
  }, [workflows]);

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
    }),
    [toggleWorkflows, toggleScheduled],
  );
}
