import { SettingRow } from '../common';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';

/**
 * What a bug report asks for besides the app version: the WebView and the
 * operating system. The AI Bridge version is the one line in the Version box
 * above, so it is not repeated here.
 */
export function EnvironmentRow() {
  const { t } = useTranslation('settings');
  const { clientInfo, osInfo } = useVersionInfo();

  return (
    <SettingRow label={t('about.versionInfo.environment')}>
      <div className="text-sm text-text-secondary">
        <span>{t('about.versionInfo.ide')}: {clientInfo ?? t('about.versionInfo.notDetected')}</span>
        <span aria-hidden="true"> · </span>
        <span>{t('about.versionInfo.os')}: {osInfo ?? t('about.versionInfo.notDetected')}</span>
      </div>
    </SettingRow>
  );
}
