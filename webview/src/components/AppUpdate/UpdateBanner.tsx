import { ArrowDownTrayIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useAppUpdateOrNull } from '@/contexts/AppUpdateContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useAppShellOrNull } from '@/components/AppShell/AppShellContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { canInstallAnyway, downloadPercent, installStatusText, isInstalling } from './installStatus';
import { Button } from '@/components/Button';

/**
 * The top banner that offers a newer AI Bridge: "AI Bridge 0.14.0 is available", with "Install and
 * restart" and a dismiss X. It stands in for the card above the user's name (`RailUpdateCard`) while the
 * rail is away or a drawer; with the rail beside the page it draws nothing, so the offer is there once.
 *
 * Nothing is downloaded until the button is clicked or the core installs it by itself (below). The X
 * hides the banner for that version until the app is started again; a newer version brings it back.
 * While an install runs the banner says how far it is and offers neither button (the app is about to
 * restart); if the install did not start
 * (a reply, a CLI update, a harness install or an MCP sign-in is running: the line names it) or failed,
 * it says so and the button is there to try again. When the only thing in the way is background tasks of
 * the CLIs, it says how many "will be stopped" and the button is "Install anyway", which gives them up.
 *
 * With `autoInstallUpdates` on (the default) the offer also says that the update installs by itself when
 * AI Bridge is idle; an automatic install that starts shows its progress here like a clicked one, and one
 * that gives way (the person came back) puts the offer back.
 *
 * Without the provider (a page rendered on its own) it draws nothing.
 */
export function UpdateBanner() {
  const update = useAppUpdateOrNull();
  const settings = useSettingsOrNull();
  const shell = useAppShellOrNull();
  const { t } = useTranslation('aibridge');
  if (shell?.railVisible && !shell.narrow) return null;
  if (!update || !update.available || !update.bannerVisible) return null;

  const { available, install, installAndRestart, dismiss } = update;
  const installing = isInstalling(install);
  const anyway = canInstallAnyway(install);
  const status = installStatusText(t, install, available.version);
  const percent = install.phase === 'downloading' ? downloadPercent(install) : null;
  // Without settings (a page rendered on its own) the default is assumed: on.
  const automatic = settings?.settings[SettingKey.AUTO_INSTALL_UPDATES] !== false;

  return (
    <div
      role="status"
      data-testid="update-banner"
      className="flex w-full z-20 items-center gap-2 border-t border-b border-state-info-border bg-state-info-bg px-4 py-1.5"
    >
      <ArrowDownTrayIcon className="h-4 w-4 shrink-0 text-state-info-fg" aria-hidden="true" />
      <span className="min-w-0 flex-1 text-caption text-state-info-fg">
        {status ?? t(automatic ? 'updates.bannerMessageAuto' : 'updates.bannerMessage', { version: available.version })}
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
        <Button variant="primary" size="sm" className="shrink-0"
          onClick={() => void installAndRestart(anyway ? { allowBackgroundTasks: true } : undefined)}
        >
          {anyway ? t('updates.installAnyway') : t('updates.install')}
        </Button>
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
