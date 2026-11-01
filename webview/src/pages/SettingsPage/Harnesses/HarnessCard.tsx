import { ArrowDownTrayIcon, ArrowPathIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS, HARNESS_NPM_PACKAGES, isAcpHarness, type HarnessId, type HarnessStatus } from '@/shared';
import { HarnessLocationField } from './HarnessLocationField';

interface HarnessCardProps {
  harness: HarnessId;
  status: HarnessStatus | null;
  checking: boolean;
  inUse: boolean;
  installing: boolean;
  installError?: string;
  onInstall?: () => void;
  onLocationSaved: () => void;
}

/** One harness: found or not, version and location, and Install for a missing (or AI Bridge-installed) one. */
export function HarnessCard({ harness, status, checking, inUse, installing, installError, onInstall, onLocationSaved }: HarnessCardProps) {
  const { t } = useTranslation('settings');
  const found = status?.installed === true;
  const state = checking ? 'checking' : found ? 'ready' : 'missing';
  // Claude Code's version and path belong to its own box below, where they can
  // also be changed; here only whether it can run a chat matters.
  const claude = harness === 'claude';
  const dot = state === 'ready' ? 'bg-state-success-fg' : state === 'missing' ? 'bg-state-error-fg' : 'bg-text-tertiary';
  // A copy AI Bridge installed can be updated the same way; others belong to whoever installed them.
  const canInstall = !!onInstall && !!status?.installable && (!found || status.source === 'managed');

  return (
    <li className="rounded-lg border border-border-default bg-surface-overlay px-4 py-3" data-harness={harness}>
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className={`inline-block w-2 h-2 rounded-full ${dot}`} aria-hidden="true" />
            <span className="font-medium text-text-primary">{HARNESS_LABELS[harness]}</span>
            {inUse && (
              <span className="rounded-full border border-accent-primary px-2 py-0.5 text-[0.7rem] text-accent-primary">{t('harnesses.inUse')}</span>
            )}
          </div>
          <p className="mt-1 text-sm text-text-secondary" role="status">
            {state === 'checking' ? t('harnesses.checking')
              : state === 'ready' ? (!claude && status?.version ? t('harnesses.readyVersion', { version: status.version }) : t('harnesses.ready'))
              : t('harnesses.notFound')}
          </p>
          {!claude && found && status?.location && (
            <p className="mt-1 text-xs text-text-tertiary break-all">
              {status.source ? `${t(`harnesses.source.${status.source}`)} · ` : ''}
              <span className="font-mono">{status.location}</span>
            </p>
          )}
          {claude && <p className="mt-1 text-xs text-text-tertiary">{t('harnesses.claudeDetails')}</p>}
          {status?.error && <p className="mt-1 text-xs text-state-error-fg whitespace-pre-wrap break-words">{status.error}</p>}
        </div>
        {canInstall && (
          <button
            type="button"
            onClick={onInstall}
            disabled={installing}
            className="inline-flex items-center justify-center gap-2 rounded px-3 py-1.5 text-sm font-medium bg-accent-primary text-[var(--accent-primary-fg)] hover:opacity-90 disabled:opacity-45"
          >
            {installing ? <ArrowPathIcon className="w-4 h-4 animate-spin" /> : <ArrowDownTrayIcon className="w-4 h-4" />}
            {found ? t('harnesses.update') : t('harnesses.install')}
          </button>
        )}
      </div>
      {isAcpHarness(harness) && (
        <>
          {canInstall && (
            <p className="mt-2 text-xs text-text-tertiary">
              {installing ? t('harnesses.installing') : t('harnesses.installNote', { package: HARNESS_NPM_PACKAGES[harness] })}
            </p>
          )}
          {installError && (
            <p role="alert" className="mt-1 text-xs text-state-error-fg whitespace-pre-wrap break-words">
              {t('harnesses.installFailed', { error: installError })}
            </p>
          )}
          <HarnessLocationField harness={harness} onSaved={onLocationSaved} />
        </>
      )}
    </li>
  );
}
