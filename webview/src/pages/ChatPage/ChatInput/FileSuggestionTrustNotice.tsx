import { useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType, workingDirName } from '@/shared';
import { InputBanner } from '../InputBanner';
import { clearFileSuggestionOffer, closeFileSuggestionOffer, useFileSuggestionOffer } from './fileSuggestionTrust';

interface TrustAnswer {
  status?: string;
  error?: string;
  fileSuggestion?: { trusted?: boolean } | null;
}

/**
 * The trust question for a project's own `fileSuggestion` command (B1). The project's
 * `.claude/settings.json` names a program for the `@` list; it would run as the user, outside the
 * sandbox, at every key typed after `@`, so it runs only once the user trusted exactly this text
 * for this project. Until then the `@` list uses the user's own command or the built-in index.
 */
export function FileSuggestionTrustNotice() {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const offer = useFileSuggestionOffer();
  const [error, setError] = useState<{ sha256: string; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  if (!offer) return null;

  const trust = async () => {
    setBusy(true);
    try {
      const answer = await send<TrustAnswer>(MessageType.UPDATE_FILE_SUGGESTION_TRUST, {
        workingDir: offer.workingDir,
        sha256: offer.sha256,
        trusted: true,
      });
      if (answer?.status === 'ok' && answer.fileSuggestion?.trusted) {
        clearFileSuggestionOffer();
        setError(null);
      } else {
        setError({ sha256: offer.sha256, text: answer?.error ?? t('chatInput.fileSuggestionTrust.failed') });
      }
    } catch {
      setError({ sha256: offer.sha256, text: t('chatInput.fileSuggestionTrust.failed') });
    } finally {
      setBusy(false);
    }
  };

  return (
    <InputBanner
      message={(
        <>
          <div>{t('chatInput.fileSuggestionTrust.message', { project: workingDirName(offer.workingDir) })}</div>
          <code className="mt-1 block break-all font-mono text-text-secondary">{offer.command}</code>
          {error?.sha256 === offer.sha256 && <div role="alert" className="mt-1 text-state-error-fg">{error.text}</div>}
        </>
      )}
      actions={(
        <button
          type="button"
          disabled={busy}
          onClick={() => { void trust(); }}
          className="rounded-md px-2 py-0.5 font-medium text-text-link hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {t('chatInput.fileSuggestionTrust.trust')}
        </button>
      )}
      onClose={closeFileSuggestionOffer}
    />
  );
}
