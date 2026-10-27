import { SettingRow } from '../common';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, LogLevel } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

const NOT_SET_VALUE = '__NOT_SET__';

/** Stored in settings.js, but nothing reads it yet. */
export function LogLevelRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const raw = scopeSettings[SettingKey.LOG_LEVEL] as LogLevel | undefined;
  const isNotSet = raw === undefined && scope === 'project';

  const options: SelectOption[] = [
    ...(scope === 'project'
      ? [{ value: NOT_SET_VALUE, label: t('advanced.debugging.logLevel.notSet'), italic: true }]
      : []),
    { value: LogLevel.DEBUG, label: t('advanced.debugging.logLevel.debug') },
    { value: LogLevel.INFO, label: t('advanced.debugging.logLevel.info') },
    { value: LogLevel.WARN, label: t('advanced.debugging.logLevel.warning') },
    { value: LogLevel.ERROR, label: t('advanced.debugging.logLevel.error') },
  ];

  return (
    <SettingRow
      label={t('advanced.debugging.logLevel.label')}
      description={t('advanced.debugging.logLevel.description')}
      isOverridden={isOverridden(SettingKey.LOG_LEVEL)}
    >
      <Select
        value={isNotSet ? NOT_SET_VALUE : (raw ?? LogLevel.INFO)}
        options={options}
        ariaLabel={t('advanced.debugging.logLevel.label')}
        onChange={(value) => {
          if (value === NOT_SET_VALUE) {
            void resetToGlobal(SettingKey.LOG_LEVEL);
            return;
          }
          void updateSetting(SettingKey.LOG_LEVEL, value as LogLevel);
        }}
        className={`bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm ${
          isNotSet ? 'text-text-tertiary' : 'text-text-primary'
        }`}
      />
    </SettingRow>
  );
}
