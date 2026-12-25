import { useRef, useState } from 'react';
import { ArrowPathIcon } from '@heroicons/react/24/outline';
import { useKeepsFocus } from '@/hooks/useKeepsFocus';
import { SettingRow } from '../common';
import { useAppUpdate } from '@/contexts/AppUpdateContext';
import { canInstallAnyway, installStatusText, isInstalling } from '@/components/AppUpdate/installStatus';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';
import { Button } from '@/components/Button';

// Checking is a secondary action: an outline button. Installing is the one
// primary action this row offers, so only that one is filled with the accent.

/** The time of a check, with its day when that was not today. */
function whenText(at: number, language: string | undefined): string {
  const date = new Date(at);
  const today = date.toDateString() === new Date().toDateString();
  return new Intl.DateTimeFormat(language, today
    ? { hour: '2-digit', minute: '2-digit' }
    : { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(date);
}

/**
 * The version that is running and, under it, how the last check for a newer one ended, whoever asked for
 * it: the start-up check, the automatic install's, or "Check for updates" here or in another window. An
 * update that was found brings "Install and restart", and an install that has begun replaces the line
 * with how far it is. This is the only place that shows the result of a check; the banner is where an
 * update is offered.
 *
 * A build that has no update feed says so here, once, in one sentence, and the button is disabled: the
 * answer is known from GET_VERSION, so nobody presses it to learn that.
 */
export function CheckForUpdatesRow() {
  const { t, i18n } = useTranslation('aibridge');
  // GET_VERSION also reads Claude Code's version, which takes a second or two. A build with an update
  // feed has named its own version by then, so the row does not wait for that answer.
  const { available, lastCheck, currentVersion, install, checkNow, installAndRestart } = useAppUpdate();
  const { pluginVersion, updatesConfigured } = useVersionInfo();
  const [checking, setChecking] = useState(false);
  // The host said so only when it was asked.
  const [noFeed, setNoFeed] = useState(false);

  const unavailable = updatesConfigured === false || noFeed;
  const installing = isInstalling(install);
  const anyway = canInstallAnyway(install);
  const checkButton = useRef<HTMLButtonElement>(null);
  const cannotCheck = checking || installing || unavailable;
  useKeepsFocus(checkButton, cannotCheck);

  const runCheck = async () => {
    setChecking(true);
    const outcome = await checkNow();
    setNoFeed(outcome.kind === 'not-configured');
    setChecking(false);
  };

  // What is under the label, most specific first.
  const failure = lastCheck?.error ? t('updates.checkFailed', { error: lastCheck.error }) : null;
  let text: string | null = null;
  let canInstall = false;
  if (unavailable) {
    text = t('updates.notConfigured');
  } else if (install.phase !== 'idle' && available) {
    text = installStatusText(t, install, available.version);
    canInstall = !installing;
  } else if (checking) {
    text = t('updates.checking');
  } else if (available) {
    // It stays on offer when a later check fails, and both are said.
    text = [t('updates.available', { version: available.version }), failure].filter(Boolean).join(' ');
    canInstall = true;
  } else if (lastCheck) {
    text = failure ?? t('updates.upToDate', { when: whenText(lastCheck.at, i18n.language) });
  } else if (currentVersion || updatesConfigured !== null) {
    text = t('updates.notChecked');
  }

  return (
    <SettingRow
      label={t('updates.version', { version: currentVersion ?? pluginVersion })}
      description={text ? <span role="status" aria-live="polite">{text}</span> : undefined}
    >
      <div className="flex items-center gap-2">
        {canInstall && (
          <Button variant="primary"
            onClick={() => void installAndRestart(anyway ? { allowBackgroundTasks: true } : undefined)}
          >
            {anyway ? t('updates.installAnyway') : t('updates.install')}
          </Button>
        )}
        <Button ref={checkButton} variant="line"
          disabled={cannotCheck}
          onClick={() => void runCheck()}
        >
          {checking && <ArrowPathIcon className="w-3 h-3 animate-spin" aria-hidden="true" />}
          {checking ? t('updates.checking') : t('updates.checkNow')}
        </Button>
      </div>
    </SettingRow>
  );
}
