import {
  ClipboardDocumentIcon,
  ClipboardDocumentCheckIcon,
  ExclamationTriangleIcon,
} from '@heroicons/react/24/outline';
import { tunnelErrorGuidance, type TunnelUiErrorCode } from '@/hooks';
import { getAdapter } from '@/adapters';
import { useTranslation } from '@/i18n';
import { useCopyToClipboard } from '@/pages/ChatPage/message-renderers/hooks/useCopyToClipboard';

interface Props {
  cloudflaredAvailable: boolean | null;
  tunnelEnabled: boolean;
  tunnelLoading: boolean;
  installing: boolean;
  awaitingInstallConsent: boolean;
  error: string | null;
  errorCode: TunnelUiErrorCode | null;
  onRetry: () => void;
  onConfirmInstall: () => void;
  onCancelInstall: () => void;
}

/**
 * Shared notice shown above the tunnel toggle in both the chat modal and the
 * settings page: an actionable error panel, an install-consent prompt when
 * cloudflared is missing, or an upfront warning that it isn't installed yet.
 */
export function TunnelStatusNotice(props: Props) {
  const {
    cloudflaredAvailable,
    tunnelEnabled,
    tunnelLoading,
    installing,
    awaitingInstallConsent,
    error,
    errorCode,
    onRetry,
    onConfirmInstall,
    onCancelInstall,
  } = props;
  const { t } = useTranslation('common');
  // Before the early returns: hooks must run in the same order on every render.
  const { copied, copy } = useCopyToClipboard();

  if (error) {
    const guidance = tunnelErrorGuidance(errorCode, error);

    return (
      <div className="py-2 px-3 text-sm text-state-error-fg bg-state-error-bg rounded space-y-2">
        <div className="font-medium">{guidance.title}</div>
        <div className="text-xs opacity-90">{guidance.detail}</div>

        {guidance.manualInstallCommand && (
          <div className="flex items-center gap-2">
            <code className="flex-1 font-mono text-xs bg-surface-raised px-2 py-1 rounded truncate">
              {guidance.manualInstallCommand}
            </code>
            <button onClick={() => void copy(guidance.manualInstallCommand as string)} className="flex-shrink-0" title={t('tunnelStatusNotice.copyCommand')}>
              {copied
                ? <ClipboardDocumentCheckIcon className="w-4 h-4 text-state-success-fg" />
                : <ClipboardDocumentIcon className="w-4 h-4 cursor-pointer" />
              }
            </button>
          </div>
        )}

        <div className="flex items-center gap-3 pt-1">
          <button onClick={onRetry} className="text-xs font-medium underline cursor-pointer">
            {t('tunnelStatusNotice.tryAgain')}
          </button>
          {guidance.helpUrl && (
            <button
              onClick={() => {
                getAdapter().openUrl(guidance.helpUrl as string)
                  .catch((err) => console.error('[TunnelStatusNotice] openUrl failed', err));
              }}
              className="text-xs underline opacity-90 cursor-pointer"
            >
              {t('tunnelStatusNotice.installGuide')}
            </button>
          )}
        </div>
      </div>
    );
  }

  if (awaitingInstallConsent) {
    return (
      <div className="py-2 px-3 text-xs text-state-warning-fg bg-state-warning-bg rounded space-y-2">
        <div className="flex items-start gap-2">
          <ExclamationTriangleIcon className="w-4 h-4 flex-shrink-0 mt-0.5" />
          <span>{t('tunnelStatusNotice.installConsent')}</span>
        </div>
        <div className="flex items-center gap-3 pt-1 ps-6">
          <button onClick={onConfirmInstall} className="text-xs font-medium underline cursor-pointer">
            {t('tunnelStatusNotice.installAndEnable')}
          </button>
          <button onClick={onCancelInstall} className="text-xs underline opacity-80 cursor-pointer">
            {t('tunnelStatusNotice.cancel')}
          </button>
        </div>
      </div>
    );
  }

  if (cloudflaredAvailable === false && !tunnelEnabled && !tunnelLoading && !installing) {
    return (
      <div className="py-2 px-3 text-xs text-state-warning-fg bg-state-warning-bg rounded flex items-start gap-2">
        <ExclamationTriangleIcon className="w-4 h-4 flex-shrink-0 mt-0.5" />
        <span>{t('tunnelStatusNotice.notInstalledWarning')}</span>
      </div>
    );
  }

  return null;
}
