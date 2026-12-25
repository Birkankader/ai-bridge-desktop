import { useBridgeContext } from '@/contexts/BridgeContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useBackgroundTaskActions } from '@/hooks/useBackgroundTaskActions';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { resolveActivityStatus } from './activityStatus';
import { useOpenChatTasks } from './taskBoard/useOpenChatTasks';

/**
 * Stable phase text, never a live region for token/elapsed-time updates. The reply's own Stop is
 * the composer's (the child chat bar's in a child chat), so this line never repeats it: it only
 * offers what that button does not, the background tasks.
 */
export function ChatActivityStatus({ waitingPermission }: { waitingPermission: boolean }) {
  const { t } = useTranslation('chat');
  const { isConnected } = useBridgeContext();
  const { isStreaming, isBusy, runtimeTask, apiRecoveryStatus, stop } = useChatStreamContext();
  const openTasks = useOpenChatTasks();
  const legacyTasks = useBackgroundTaskActions();
  const native = useNativeTasks();
  const runningCount = native?.isNative ? native.runningCount : legacyTasks.runningCount;
  const { confirm, confirmDialog } = useConfirmDialog();
  const status = resolveActivityStatus({ connected: isConnected, permission: waitingPermission,
    recoveryPhase: apiRecoveryStatus?.phase, taskState: runtimeTask?.state,
    busy: isBusy, streaming: isStreaming, backgroundCount: runningCount });
  const active = isStreaming || isBusy;
  if (!status) return null;
  // Without a reply in progress only the background tasks stop; the question
  // must not promise to stop a response that is not there.
  const stopLabel = t(native?.isNative ? 'delegation.stopAll' : active ? 'activityStatus.stopAll' : 'activityStatus.stopBackground');
  const stopAll = async () => {
    const approved = await confirm({ title: stopLabel,
      message: t(native?.isNative ? 'delegation.stopAllConfirm' : active ? 'activityStatus.stopAllConfirm' : 'activityStatus.stopBackgroundConfirm', { count: runningCount }),
      confirmLabel: stopLabel, variant: 'danger' });
    if (approved && isConnected) {
      if (active || native?.isNative) stop();
      if (!native?.isNative) legacyTasks.cancelAllRunning();
    }
  };
  return <div data-activity-status={status} className="mx-auto max-w-column px-4 py-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-text-secondary">
    <span role="status" aria-live="polite" aria-atomic="true" className="min-w-0 flex-1">{t(native?.isNative && status === 'background' ? 'activityStatus.subtasks' : `activityStatus.${status}`)}</span>
    {(status === 'queued' || status === 'resuming') && <button type="button" className="min-h-8 underline underline-offset-2"
      onClick={() => void openSettingsAt(Route.SETTINGS_CHAT, { settingId: 'concurrent-chats' })}>
      {t('aibridge:runtime.changeLimit')}
    </button>}
    {runningCount > 0 && <>
      <button type="button" className="min-h-8 underline underline-offset-2" onClick={() => openTasks?.()}>
        {t(native?.isNative ? 'activityStatus.openSubtasks' : 'activityStatus.openBackground', { count: runningCount })}
      </button>
      {(!native?.isNative || !active) && <button type="button" className="min-h-8 text-state-error-fg disabled:opacity-50" disabled={!isConnected} onClick={() => void stopAll()}>
        {stopLabel}
      </button>}
    </>}
    {confirmDialog}
  </div>;
}
