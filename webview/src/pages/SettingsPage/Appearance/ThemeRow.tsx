import { CheckIcon } from '@heroicons/react/20/solid';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, ThemeMode } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { readPalette } from '@/theme/customTheme';
import { ThemePreview } from './ThemePreview';

const KEY = 'appearance.theme.colorTheme';

export function ThemeRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings, scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const value = scopeSettings.theme ?? (scope === 'project' ? undefined : ThemeMode.SYSTEM);
  const palette = readPalette(scopeSettings.customTheme ?? (scope === 'project' ? settings.customTheme : undefined));
  const modes = [
    [ThemeMode.SYSTEM, t(`${KEY}.systemOs`)],
    [ThemeMode.LIGHT, t(`${KEY}.light`)],
    [ThemeMode.DARK, t(`${KEY}.dark`)],
    [ThemeMode.MODERN_TECHNICAL, 'Modern Technical'],
    [ThemeMode.CUSTOM, t(`${KEY}.custom`)],
  ] as const;
  const inherit = async () => {
    if (scopeSettings.customTheme !== undefined) await resetToGlobal(SettingKey.CUSTOM_THEME);
    await resetToGlobal(SettingKey.THEME);
  };

  return (
    <SettingRow stacked label={t(`${KEY}.label`)} description={t(`${KEY}.description`)}
      isOverridden={isOverridden(SettingKey.THEME)}>
      <fieldset disabled={isOverridden(SettingKey.THEME)} className="m-0 min-w-0 border-0 p-0">
        <legend className="sr-only">{t(`${KEY}.label`)}</legend>
        {scope === 'project' && (
          <label className="mb-3 flex items-center gap-2 text-sm text-text-secondary">
            <input type="radio" name="theme" checked={value === undefined} onChange={() => void inherit()} />
            {t(`${KEY}.notSet`)}
          </label>
        )}
        <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7.2rem),1fr))] gap-2">
          {modes.map(([mode, label]) => (
            <label key={mode} className="relative min-w-0 cursor-pointer">
              <input className="peer sr-only" type="radio" name="theme" value={mode}
                checked={value === mode} onChange={() => void updateSetting(SettingKey.THEME, mode)} />
              <span className="block overflow-hidden rounded-lg border border-border-default bg-surface-raised hover:border-border-strong peer-checked:border-accent-primary peer-checked:ring-1 peer-checked:ring-accent-primary peer-focus-visible:outline peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-border-focus">
                <ThemePreview mode={mode} palette={palette} />
                <span className="flex min-h-8 items-center justify-between gap-1 px-2 py-1.5 text-xs font-medium text-text-primary">
                  {label}{value === mode && <CheckIcon aria-hidden="true" className="h-4 w-4 shrink-0 text-accent-primary" />}
                </span>
              </span>
            </label>
          ))}
        </div>
        {value === ThemeMode.CUSTOM && (
          <div className="mt-3 flex flex-wrap gap-3">
            {(['background', 'accent'] as const).map(key => (
              <label key={key} className="flex items-center gap-2 text-sm text-text-secondary">
                <input type="color" value={palette[key]} disabled={isOverridden(SettingKey.CUSTOM_THEME)}
                  onChange={e => void updateSetting(SettingKey.CUSTOM_THEME, { ...palette, [key]: e.target.value })}
                  className="h-8 w-10 cursor-pointer rounded border border-border-default bg-surface-raised p-0.5" />
                {t(`${KEY}.${key}`)}
              </label>
            ))}
          </div>
        )}
      </fieldset>
    </SettingRow>
  );
}
