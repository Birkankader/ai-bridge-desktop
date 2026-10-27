import { ArrowPathIcon } from '@heroicons/react/24/outline';
import { SettingRow } from '../common';
import { CliUpdateControl } from './CliUpdateControl';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';

/** The installed Claude Code version, with the update the CLI's own `claude update` would apply. */
export function CliVersionRow() {
  const { t } = useTranslation('settings');
  const { cliVersion, refresh, isLoading } = useVersionInfo();

  return (
    <SettingRow label={t('about.versionInfo.cliVersion', { appName: 'Claude Code' })}>
      <div className="flex items-center gap-2">
        <CliUpdateControl />
        <span className="text-sm text-text-secondary">{cliVersion ?? t('about.versionInfo.notDetected')}</span>
        <button
          type="button"
          onClick={refresh}
          disabled={isLoading}
          aria-label={t('about.versionInfo.refreshVersion')}
          title={t('about.versionInfo.refresh')}
          className="text-text-tertiary hover:text-text-secondary disabled:opacity-50 disabled:cursor-not-allowed transition-colors"
        >
          <ArrowPathIcon className={`w-3.5 h-3.5 ${isLoading ? 'animate-spin' : ''}`} />
        </button>
      </div>
    </SettingRow>
  );
}
