import { ExclamationTriangleIcon } from '@heroicons/react/24/outline';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';

/**
 * The top banner warning that the global settings file (`~/.ai-bridge/settings.js`)
 * exists but could not be read or parsed.
 *
 * The backend keeps running on defaults and refuses to overwrite the file, so
 * without this notice the only sign of the problem was the first save failing.
 * It is deliberately not dismissible: it goes away when the file reads again
 * (or is removed), which is the action it is asking for.
 */
export function SettingsFileWarningBanner() {
  const { settingsFileProblem } = useSettings();
  const { t } = useTranslation('chat');

  if (!settingsFileProblem) return null;

  return (
    <div
      role="alert"
      className="w-full z-20 border-t border-b border-state-warning-border bg-state-warning-bg px-4 py-1.5 flex items-start gap-2"
    >
      <ExclamationTriangleIcon className="h-4 w-4 shrink-0 text-state-warning-fg mt-0.5" aria-hidden="true" />
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-state-warning-fg text-[0.8461rem]">
          {t('settingsFileWarning.title')}
        </span>
        <span className="text-state-warning-fg text-[0.77rem] opacity-90 break-all font-mono" dir="ltr" data-testid="settings-file-path">
          {settingsFileProblem.filePath}
        </span>
        <span className="text-state-warning-fg text-[0.8461rem] opacity-80">
          {t('settingsFileWarning.reason', { reason: settingsFileProblem.reason })}
        </span>
        <span className="text-state-warning-fg text-[0.8461rem] opacity-70">
          {t('settingsFileWarning.hint')}
        </span>
      </div>
    </div>
  );
}
