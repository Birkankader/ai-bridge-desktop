import { useCallback, useMemo } from 'react';
import { Route } from '@/router';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { useSessionContext } from '@/contexts/SessionContext';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useScheduledMessages } from '@/contexts/ScheduledMessagesContext';
import { DockItemId } from '@/types/settings';

/**
 * One `activate` per dock item, so the dock icon and the ⋮ menu row trigger the
 * exact same thing. Keeping them here — rather than duplicating a click handler
 * in each view — is what makes "wherever you click it, it behaves the same" a
 * structural property instead of a convention someone has to remember.
 *
 * Panel items (scheduled messages, background tasks) TOGGLE, matching what their
 * icons have always done: clicking an open panel's icon closes it.
 */
export type DockItemActions = Partial<Record<DockItemId, () => void>>;

export function useDockItemActions(): DockItemActions {
  const { openNewTab } = useSessionContext();
  const workflows = useWorkflowState();
  const scheduled = useScheduledMessages();

  const openSettings = useCallback(() => {
    // Honours the user's "Open Settings as" preference (overlay vs dedicated tab)
    // — the same helper every other entry point into settings uses.
    void openSettingsAt(Route.SETTINGS_GENERAL);
  }, []);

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
      [DockItemId.SCHEDULED_MESSAGES]: toggleScheduled,
      [DockItemId.BACKGROUND_TASKS]: toggleWorkflows,
      [DockItemId.SETTINGS]: openSettings,
      [DockItemId.NEW_TAB]: openNewTab,
    }),
    [toggleScheduled, toggleWorkflows, openSettings, openNewTab],
  );
}
