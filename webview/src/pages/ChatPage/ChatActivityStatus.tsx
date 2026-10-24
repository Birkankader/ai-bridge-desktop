import { useBridgeContext } from '@/contexts/BridgeContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useWorkflowState } from '@/contexts/WorkflowStateContext';
import { useBackgroundTaskActions } from '@/hooks/useBackgroundTaskActions';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useTranslation } from '@/i18n';
import { resolveActivityStatus } from './activityStatus';

/** Stable phase text, never a live region for token/elapsed-time updates. */
export function ChatActivityStatus({ waitingPermission }: { waitingPermission: boolean }) {
  const { t } = useTranslation('chat');
  const { isConnected } = useBridgeContext();
  const { isStreaming, isBusy, runtimeTask, apiRecoveryStatus, stop } = useChatStreamContext();
  const { openPanel } = useWorkflowState();
  const { runningCount, cancelAllRunning } = useBackgroundTaskActions();
  const { confirm, confirmDialog } = useConfirmDialog();
  const status = resolveActivityStatus({ connected: isConnected, permission: waitingPermission,
    recoveryPhase: apiRecoveryStatus?.phase, taskState: runtimeTask?.state,
    busy: isBusy, streaming: isStreaming, backgroundCount: runningCount });
  const active = isStreaming || isBusy;
  if (!status) return null;
  // Without a reply in progress only the background tasks stop; the question
  // must not promise to stop a response that is not there.
  const stopLabel = t(active ? 'activityStatus.stopAll' : 'activityStatus.stopBackground');
  const stopAll = async () => {
    const approved = await confirm({ title: stopLabel,
      message: t(active ? 'activityStatus.stopAllConfirm' : 'activityStatus.stopBackgroundConfirm', { count: runningCount }),
      confirmLabel: stopLabel, variant: 'danger' });
    if (approved && isConnected) {
      if (active) stop();
      cancelAllRunning();
    }
  };
  return <div className="mx-auto max-w-[44rem] px-4 py-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-text-secondary">
    <span role="status" aria-live="polite" aria-atomic="true" className="min-w-0 flex-1">{t(`activityStatus.${status}`)}</span>
    {runningCount > 0 && <>
      <button type="button" className="min-h-8 underline underline-offset-2" onClick={() => openPanel()}>
        {t('activityStatus.openBackground', { count: runningCount })}
      </button>
      <button type="button" className="min-h-8 text-state-error-fg disabled:opacity-50" disabled={!isConnected} onClick={() => void stopAll()}>
        {stopLabel}
      </button>
    </>}
    {active && <button type="button" className="min-h-8 disabled:opacity-50" disabled={!isConnected} onClick={() => stop()}>
      {t('activityStatus.stopReply')}
    </button>}
    {confirmDialog}
  </div>;
}
