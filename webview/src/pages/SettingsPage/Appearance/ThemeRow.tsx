import { SettingRow } from '../common';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, ThemeMode } from '@/types/settings';
import { isJetBrains } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

const NOT_SET_VALUE = '__NOT_SET__';
const SWATCH_COLORS = ['--surface-base', '--surface-raised', '--surface-hover', '--accent-primary', '--text-primary'];

export function ThemeRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const raw = scopeSettings[SettingKey.THEME] as ThemeMode | undefined;
  const isNotSet = raw === undefined && scope === 'project';
  const value = isNotSet ? NOT_SET_VALUE : (raw ?? ThemeMode.SYSTEM);

  const options: SelectOption[] = [
    ...(scope === 'project'
      ? [{ value: NOT_SET_VALUE, label: t('appearance.theme.colorTheme.notSet'), italic: true }]
      : []),
    {
      // In JetBrains mode this is "System (IDE)", and picking it takes the IDE's
      // actual colors, not merely its light/dark bit (the `ide-theme-sync`
      // effect in SettingsContext). There is no separate sync toggle.
      value: ThemeMode.SYSTEM,
      label: isJetBrains() ? t('appearance.theme.colorTheme.systemIde') : t('appearance.theme.colorTheme.systemOs'),
    },
    { value: ThemeMode.LIGHT, label: t('appearance.theme.colorTheme.light') },
    { value: ThemeMode.DARK, label: t('appearance.theme.colorTheme.dark') },
    { value: ThemeMode.MODERN_TECHNICAL, label: 'Modern Technical' },
  ];

  return (
    <SettingRow
      label={t('appearance.theme.colorTheme.label')}
      description={t('appearance.theme.colorTheme.description')}
      isOverridden={isOverridden(SettingKey.THEME)}
    >
      <div>
        <Select
          value={value}
          options={options}
          ariaLabel={t('appearance.theme.colorTheme.label')}
          onChange={(next) => {
            if (next === NOT_SET_VALUE) {
              void resetToGlobal(SettingKey.THEME);
              return;
            }
            void updateSetting(SettingKey.THEME, next as ThemeMode);
          }}
          className={`bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm ${
            isNotSet ? 'text-text-tertiary' : 'text-text-primary'
          }`}
        />
        {value === ThemeMode.MODERN_TECHNICAL && (
          <div className="workbench-theme-swatch" aria-hidden="true">
            {SWATCH_COLORS.map(color => <i key={color} style={{ background: `var(${color})` }} />)}
          </div>
        )}
      </div>
    </SettingRow>
  );
}
