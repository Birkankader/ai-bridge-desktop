import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { BugReportField } from './BugReportField';

/**
 * The mail server bug reports go through, and its port: the company's own (`mail.example.com`,
 * 25) until changed. No password: the server takes mail for the company's addresses from inside its
 * network. Global only, like the recipients.
 */
export function BugReportServerRow() {
  const { t } = useTranslation('settings');
  const { settings, updateSettingWithScope } = useSettings();
  const hostLabel = t('bugReport.server.host');
  const portLabel = t('bugReport.server.port');
  const host = settings[SettingKey.BUG_REPORT_SMTP_HOST] || DEFAULT_SETTINGS[SettingKey.BUG_REPORT_SMTP_HOST];
  const port = settings[SettingKey.BUG_REPORT_SMTP_PORT] ?? DEFAULT_SETTINGS[SettingKey.BUG_REPORT_SMTP_PORT];

  return (
    <SettingRow label={t('bugReport.server.label')} description={t('bugReport.server.description')}>
      <div className="flex flex-wrap items-start gap-2">
        <BugReportField
          stored={host}
          onSave={(next) => updateSettingWithScope(
            SettingKey.BUG_REPORT_SMTP_HOST,
            next || DEFAULT_SETTINGS[SettingKey.BUG_REPORT_SMTP_HOST],
            'global',
            { throwOnError: true },
          )}
          label={hostLabel}
          spellCheck={false}
          className="w-52"
        />
        <BugReportField
          stored={String(port)}
          onSave={async (next) => {
            const value = next === '' ? DEFAULT_SETTINGS[SettingKey.BUG_REPORT_SMTP_PORT] : Number(next);
            if (!Number.isInteger(value) || value < 1 || value > 65535) throw new Error(t('bugReport.server.badPort'));
            await updateSettingWithScope(SettingKey.BUG_REPORT_SMTP_PORT, value, 'global', { throwOnError: true });
          }}
          label={portLabel}
          inputMode="numeric"
          className="w-20"
        />
      </div>
    </SettingRow>
  );
}
