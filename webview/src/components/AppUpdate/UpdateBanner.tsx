import { ArrowDownTrayIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { useTranslation } from '@/i18n';
import { canInstallAnyway, downloadPercent, installStatusText, isInstalling } from './installStatus';

/**
 * The top banner that offers a newer AI Bridge: "AI Bridge 0.14.0 is available", with "Install and
 * restart" and a dismiss X. It shows in the chat's BannerArea and on the project selector.
 *
 * Nothing is downloaded until the button is clicked. The X hides the banner for that version until
 * the app is started again; a newer version brings it back. While an install runs the banner says how
 * far it is and offers neither button (the app is about to restart); if the install did not start
 * (a reply, a CLI update, a harness install or an MCP sign-in is running: the line names it) or failed,
 * it says so and the button is there to try again. When the only thing in the way is background tasks of
 * the CLIs, it says how many "will be stopped" and the button is "Install anyway", which gives them up.
 *
 * Without the provider (a page rendered on its own) it draws nothing.
 */
export function UpdateBanner() {
  const update = useAppUpdateOrNull();
  const { t } = useTranslation('aibridge');
  if (!update || !update.available || !update.bannerVisible) return null;

  const { available, install, installAndRestart, dismiss } = update;
  const installing = isInstalling(install);
  const anyway = canInstallAnyway(install);
  const status = installStatusText(t, install, available.version);
  const percent = install.phase === 'downloading' ? downloadPercent(install) : null;

  return (
    <div
      role="status"
      data-testid="update-banner"
      className="flex w-full z-20 items-center gap-2 border-t border-b border-state-info-border bg-state-info-bg px-4 py-1.5"
    >
      <ArrowDownTrayIcon className="h-4 w-4 shrink-0 text-state-info-fg" aria-hidden="true" />
      <span className="min-w-0 flex-1 text-[0.8461rem] text-state-info-fg">
        {status ?? t('updates.bannerMessage', { version: available.version })}
      </span>
      {percent !== null && (
        <progress
          value={percent}
          max={100}
          aria-label={status ?? undefined}
          className="h-1.5 w-24 shrink-0 overflow-hidden rounded"
        />
      )}
      {!installing && (
        <button
          type="button"
          onClick={() => void installAndRestart(anyway ? { allowBackgroundTasks: true } : undefined)}
          className="shrink-0 rounded px-2 py-0.5 text-xs font-medium bg-accent-primary-hover hover:bg-accent-primary text-text-primary transition-colors"
        >
          {anyway ? t('updates.installAnyway') : t('updates.install')}
        </button>
      )}
      {!installing && (
        <button
          type="button"
          onClick={dismiss}
          aria-label={t('updates.dismiss')}
          className="shrink-0 rounded p-0.5 text-state-info-fg hover:bg-surface-hover transition-colors"
        >
          <XMarkIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      )}
    </div>
  );
}
