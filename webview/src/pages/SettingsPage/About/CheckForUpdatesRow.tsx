import { useState } from 'react';
import { ArrowPathIcon } from '@heroicons/react/24/outline';
import { SettingRow } from '../common';
import { useAppUpdate, type CheckOutcome } from '@/contexts/AppUpdateContext';
import { canInstallAnyway, installStatusText, isInstalling } from '@/components/AppUpdate/installStatus';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';

// Checking is a secondary action: an outline button. Installing is the one
// primary action this row offers, so only that one is filled with the accent.
const CHECK_BUTTON_CLASS =
  'flex items-center gap-1 text-sm px-3 py-1.5 rounded border border-border-default text-text-primary ' +
  'hover:bg-surface-hover disabled:opacity-45 disabled:cursor-not-allowed transition-colors';
const INSTALL_BUTTON_CLASS =
  'flex items-center gap-1 text-sm font-medium px-3 py-1.5 rounded ' +
  'bg-accent-primary-hover hover:bg-accent-primary text-text-primary ' +
  'disabled:opacity-50 disabled:cursor-not-allowed transition-colors';

type Shown = 'checking' | CheckOutcome | null;

/**
 * "Check now", with what it found written under it: up to date, an update (with "Install and restart"),
 * a build without an update feed, or the reason the check failed.
 *
 * A build that has no update feed says so here, once, in one sentence, and the button is disabled: the
 * answer is known from GET_VERSION, so nobody presses it to learn that.
 *
 * An update that the start-up check already found is shown as soon as the page opens, and an install
 * that has begun replaces the result with how far it is. This is the only place that shows the result
 * of a check; the banner is where an update is offered.
 */
export function CheckForUpdatesRow() {
  const { t } = useTranslation('aibridge');
  const { available, install, checkNow, installAndRestart } = useAppUpdate();
  const { updatesConfigured } = useVersionInfo();
  const [shown, setShown] = useState<Shown>(null);

  const unavailable = updatesConfigured === false || (shown !== null && shown !== 'checking' && shown.kind === 'not-configured');
  const checking = shown === 'checking';
  const installing = isInstalling(install);
  const anyway = canInstallAnyway(install);

  const runCheck = async () => {
    setShown('checking');
    setShown(await checkNow());
  };

  // What is under the label, most specific first.
  let text: string | null = null;
  let canInstall = false;
  if (unavailable) {
    text = t('updates.notConfigured');
  } else if (install.phase !== 'idle' && available) {
    text = installStatusText(t, install, available.version);
    canInstall = !installing;
  } else if (checking) {
    text = t('updates.checking');
  } else if (shown && shown.kind === 'error') {
    text = t('updates.checkFailed', { error: shown.error });
  } else if (shown && shown.kind === 'up-to-date') {
    text = t('updates.upToDate', { version: shown.currentVersion });
  } else if (available) {
    text = t('updates.available', { version: available.version });
    canInstall = true;
  }

  return (
    <SettingRow
      label={t('updates.checkNow')}
      description={text ? <span role="status" aria-live="polite">{text}</span> : undefined}
    >
      <div className="flex items-center gap-2">
        {canInstall && (
          <button
            type="button"
            className={INSTALL_BUTTON_CLASS}
            onClick={() => void installAndRestart(anyway ? { allowBackgroundTasks: true } : undefined)}
          >
            {anyway ? t('updates.installAnyway') : t('updates.install')}
          </button>
        )}
        <button
          type="button"
          className={CHECK_BUTTON_CLASS}
          disabled={checking || installing || unavailable}
          onClick={() => void runCheck()}
        >
          {checking && <ArrowPathIcon className="w-3 h-3 animate-spin" aria-hidden="true" />}
          {checking ? t('updates.checking') : t('updates.checkNow')}
        </button>
      </div>
    </SettingRow>
  );
}
