import { SettingRow } from '../common';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useTranslation } from '@/i18n';

/** The version of AI Bridge that is running. (A build without an update feed says so under "Check now".) */
export function UpdateVersionRow() {
  const { t } = useTranslation('aibridge');
  const { pluginVersion } = useVersionInfo();

  return (
    <SettingRow label={t('updates.version')}>
      <span className="text-sm text-text-secondary">{pluginVersion}</span>
    </SettingRow>
  );
}
