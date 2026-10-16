import { ArrowPathIcon } from '@heroicons/react/24/outline';
import { SettingSection, SettingRow } from '../common';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';
import { CliUpdateControl } from './CliUpdateControl';
import { APP_NAME, APP_OWNER } from '@/config/app';

export function AboutSettings({ versionOnly = false }: { versionOnly?: boolean } = {}) {
  const { t } = useTranslation('settings');
  const { pluginVersion, cliVersion, clientInfo, osInfo, refresh, isLoading } = useVersionInfo();

  return (
    <div>
      <h2 className="text-xl font-semibold text-text-primary mb-6">
        {t('about.heading')}
      </h2>

      <SettingSection title={t('about.versionInfo.title')}>
        <SettingRow label={t('about.versionInfo.pluginVersion')}>
          <span className="text-sm text-text-secondary">{pluginVersion}</span>
        </SettingRow>

        <SettingRow label={t('about.versionInfo.cliVersion', { appName: 'Claude Code' })}>
          <div className="flex items-center gap-2">
            <CliUpdateControl />
            <span className="text-sm text-text-secondary">{cliVersion ?? t('about.versionInfo.notDetected')}</span>
            <button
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

        {/* Both rows exist so a bug report can be filled in without hunting through
            IDE menus — see issue #320. */}
        <SettingRow label={t('about.versionInfo.ide')}>
          <span className="text-sm text-text-secondary">
            {clientInfo ?? t('about.versionInfo.notDetected')}
          </span>
        </SettingRow>

        <SettingRow label={t('about.versionInfo.os')}>
          <span className="text-sm text-text-secondary">
            {osInfo ?? t('about.versionInfo.notDetected')}
          </span>
        </SettingRow>
      </SettingSection>

      {!versionOnly && <>
      <SettingSection title={APP_NAME}>
        <SettingRow label={t('aibridge:independence.owner')}>
          <span className="text-sm text-text-secondary">{APP_OWNER}</span>
        </SettingRow>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('aibridge:independence.description')}</p>
      </SettingSection>
      <SettingSection title={t('aibridge:independence.helpTitle')}>
        <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('aibridge:independence.help')}</p>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('aibridge:independence.installInstructions')}</p>
      </SettingSection>
      <SettingSection title={t('aibridge:independence.creditsTitle')}>
        <p className="py-4 text-sm leading-relaxed text-text-secondary">{t('aibridge:independence.credits')}</p>
        <p className="pb-4 text-sm leading-relaxed text-text-secondary">{t('aibridge:independence.providerCredit')}</p>
      </SettingSection>
      </>}
    </div>
  );
}
