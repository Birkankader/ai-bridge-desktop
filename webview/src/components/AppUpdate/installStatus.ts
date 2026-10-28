import type { TFunction } from 'i18next';
import type { InstallState } from '@/contexts/AppUpdateContext';

/** Whole percent of a download, or null while the size is not known. */
export function downloadPercent(install: InstallState): number | null {
  if (install.downloaded === undefined || !install.total || install.total <= 0) return null;
  return Math.min(100, Math.floor((install.downloaded / install.total) * 100));
}

/** An install that has begun and has not stopped: the app is going to restart. */
export function isInstalling(install: InstallState): boolean {
  return install.phase === 'starting' || install.phase === 'downloading' || install.phase === 'installing';
}

/**
 * The install stopped for background tasks of the CLIs, which the user may give up ("Install anyway").
 * Every other reason to wait is for the user to wait out.
 */
export function canInstallAnyway(install: InstallState): boolean {
  return install.phase === 'busy' && install.busyReason === 'backgroundTasks';
}

/** The line that names the work an install waits for (`t` is the `aibridge` namespace). */
function busyText(t: TFunction, install: InstallState): string {
  switch (install.busyReason) {
    case 'cliUpdate':
      return t('updates.busyCliUpdate');
    case 'harnessInstall':
      return t('updates.busyHarnessInstall');
    case 'mcpSignIn':
      return t('updates.busyMcpSignIn');
    case 'rewind':
      return t('updates.busyRewind');
    case 'mcpConfig':
      return t('updates.busyMcpConfig');
    case 'backgroundTasks':
      return t('updates.busyBackgroundTasks', { count: install.backgroundTasks ?? 0 });
    case 'reply':
    default:
      return t('updates.busyReply');
  }
}

/**
 * The one line that says how an install is going (`t` is the `aibridge` namespace), or null when none was
 * started. Shared by the banner and Settings so both say the same thing.
 */
export function installStatusText(t: TFunction, install: InstallState, version: string): string | null {
  switch (install.phase) {
    case 'idle':
      return null;
    case 'starting':
      return t('updates.starting');
    case 'downloading': {
      const percent = downloadPercent(install);
      return percent === null
        ? t('updates.downloadingUnknown', { version })
        : t('updates.downloading', { version, percent });
    }
    case 'installing':
      return t('updates.installing', { version });
    case 'busy':
      return busyText(t, install);
    case 'failed':
      return t('updates.failed', { error: install.error ?? '' });
  }
}
