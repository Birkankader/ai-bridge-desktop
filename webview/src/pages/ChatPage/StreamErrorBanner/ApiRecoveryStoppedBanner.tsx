import { ArrowPathIcon, ExclamationTriangleIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import type { ApiRecoveryStoppedError } from '@/hooks/apiRecoveryStoppedError';

interface Props {
    error: ApiRecoveryStoppedError;
}

/**
 * Automatic recovery gave up on a temporary failure. Says so plainly, notes
 * that nothing was lost, and offers to continue where the reply stopped.
 */
export const ApiRecoveryStoppedBanner = ({ error }: Props) => {
    const { t } = useTranslation('chat');
    const { continue: continueReply, clearError, isBusy } = useChatStreamContext();
    const { isConnected } = useBridgeContext();
    const agent = agentName(useChatHarness());

    return (
        <div role="alert" className="mx-4 my-2 flex items-start gap-2 px-3 py-2 rounded-md bg-state-warning-bg border border-state-warning-border text-state-warning-fg text-xs">
            <ExclamationTriangleIcon className="h-4 w-4 shrink-0 mt-px" aria-hidden="true" />
            <div className="min-w-0 flex-1">
                <p className="font-medium">{t(`apiRecovery.stopped.${error.kind}`)}</p>
                <p className="opacity-90">{t(error.kind === 'output' ? 'apiRecovery.stoppedHintOutput' : 'apiRecovery.stoppedHint', { agent })}</p>
            </div>
            <button type="button" onClick={continueReply} disabled={isBusy || isConnected === false}
                className="shrink-0 inline-flex items-center gap-1 rounded px-2 py-0.5 font-medium border border-state-warning-border hover:bg-state-warning-border/30 disabled:opacity-50 disabled:cursor-not-allowed">
                <ArrowPathIcon className="h-3.5 w-3.5" aria-hidden="true" />
                {t('apiRecovery.resumeNow')}
            </button>
            <button type="button" onClick={clearError} aria-label={t('serviceError.dismiss')} title={t('serviceError.dismiss')}
                className="shrink-0 rounded p-0.5 opacity-70 hover:opacity-100">
                <XMarkIcon className="h-3.5 w-3.5" />
            </button>
        </div>
    );
};
