import { SettingSection, SettingRow } from '../common';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';

/**
 * What a bug report asks for, without hunting through IDE menus (#320). The
 * Claude Code version and its update live with the other Claude Code settings.
 */
export function VersionInfoSection() {
  const { t } = useTranslation('settings');
  const { pluginVersion, clientInfo, osInfo } = useVersionInfo();

  return (
    <SettingSection title={t('about.versionInfo.title')}>
      <SettingRow label={t('about.versionInfo.pluginVersion')}>
        <span className="text-sm text-text-secondary">{pluginVersion}</span>
      </SettingRow>
      <SettingRow label={t('about.versionInfo.ide')}>
        <span className="text-sm text-text-secondary">{clientInfo ?? t('about.versionInfo.notDetected')}</span>
      </SettingRow>
      <SettingRow label={t('about.versionInfo.os')}>
        <span className="text-sm text-text-secondary">{osInfo ?? t('about.versionInfo.notDetected')}</span>
      </SettingRow>
    </SettingSection>
  );
}
