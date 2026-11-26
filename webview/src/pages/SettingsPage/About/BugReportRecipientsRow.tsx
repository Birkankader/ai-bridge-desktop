import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { BugReportField } from './BugReportField';

/**
 * Where the bug report form (the bug button at the foot of the rail) mails a report: one address,
 * or a few separated by commas. Empty until the user names one, and the form cannot send until
 * then. Global only: a cloned repository must not send a user's logs somewhere else. The core
 * checks the addresses and refuses a save it could not send to.
 */
export function BugReportRecipientsRow() {
  const { t } = useTranslation('settings');
  const { settings, updateSettingWithScope } = useSettings();
  const label = t('bugReport.to.label');

  return (
    <SettingRow label={label} description={t('bugReport.to.description')}>
      <BugReportField
        stored={settings[SettingKey.BUG_REPORT_TO] ?? ''}
        onSave={(next) => updateSettingWithScope(SettingKey.BUG_REPORT_TO, next, 'global', { throwOnError: true })}
        label={label}
        inputMode="email"
        placeholder={t('bugReport.to.placeholder')}
        className="w-64"
      />
    </SettingRow>
  );
}
