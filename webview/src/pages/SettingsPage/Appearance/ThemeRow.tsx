import { useId } from 'react';
import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey, ThemeMode } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { readPalette } from '@/theme/customTheme';
import { readSceneSetting, sceneThemeOf } from '@/theme/sceneThemes';
import { RadioCard } from './RadioCard';
import { ScenePicker, ScenePicture } from './ScenePicker';
import { ThemePreview } from './ThemePreview';

const KEY = 'appearance.theme.colorTheme';

export function ThemeRow() {
  // The row can be on the page twice (its page waits behind the search results): a name of its own per copy.
  const group = useId();
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  const { settings, scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const value = scopeSettings.theme ?? (scope === 'project' ? undefined : ThemeMode.SYSTEM);
  const palette = readPalette(scopeSettings.customTheme ?? (scope === 'project' ? settings.customTheme : undefined));
  const sceneSetting = readSceneSetting(scopeSettings.sceneTheme ?? (scope === 'project' ? settings.sceneTheme : undefined));
  const modes = [
    [ThemeMode.SYSTEM, t(`${KEY}.systemOs`)],
    [ThemeMode.LIGHT, t(`${KEY}.light`)],
    [ThemeMode.DARK, t(`${KEY}.dark`)],
    [ThemeMode.MODERN_TECHNICAL, 'Modern Technical'],
    [ThemeMode.SCENE, t(`${KEY}.scene`)],
    [ThemeMode.CUSTOM, t(`${KEY}.custom`)],
  ] as const;
  const inEffect = settings.theme ?? ThemeMode.SYSTEM;
  const nameInEffect = modes.find(([mode]) => mode === inEffect)?.[1] ?? inEffect;
  const inherit = async () => {
    if (scopeSettings.customTheme !== undefined) await resetToGlobal(SettingKey.CUSTOM_THEME);
    if (scopeSettings.sceneTheme !== undefined) await resetToGlobal(SettingKey.SCENE_THEME);
    await resetToGlobal(SettingKey.THEME);
  };

  return (
    <SettingRow stacked label={t(`${KEY}.label`)} description={t(`${KEY}.description`)}
      isOverridden={isOverridden(SettingKey.THEME)}>
      <fieldset disabled={isOverridden(SettingKey.THEME)} className="m-0 min-w-0 border-0 p-0">
        <legend className="sr-only">{t(`${KEY}.label`)}</legend>
        {scope === 'project' && (
          <label className="mb-3 flex items-center gap-2 text-sm text-text-secondary">
            <input type="radio" name={group} checked={value === undefined} onChange={() => void inherit()} />
            {inheritLabel(value === undefined, nameInEffect)}
          </label>
        )}
        <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,7.2rem),1fr))] gap-2">
          {modes.map(([mode, label]) => (
            <RadioCard key={mode} name={group} value={mode} label={label} checked={value === mode}
              onChoose={() => void updateSetting(SettingKey.THEME, mode)}>
              {mode === ThemeMode.SCENE ? <ScenePicture theme={sceneThemeOf(sceneSetting)} /> : <ThemePreview mode={mode} palette={palette} />}
            </RadioCard>
          ))}
        </div>
        {value === ThemeMode.SCENE && (
          <ScenePicker value={sceneSetting} lowResource={settings.lowResourceMode === true}
            onChange={(next) => void updateSetting(SettingKey.SCENE_THEME, next)} />
        )}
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
