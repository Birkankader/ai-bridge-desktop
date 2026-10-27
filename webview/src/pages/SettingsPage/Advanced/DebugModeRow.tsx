import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Stored in settings.js, but nothing reads it yet. */
export function DebugModeRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting, scope } = useSettings();
  const raw = scopeSettings[SettingKey.DEBUG_MODE] as boolean | undefined;
  const isNotSet = raw === undefined && scope === 'project';

  const toggle = (
    <ToggleSwitch
      checked={raw ?? false}
      onChange={(checked) => updateSetting(SettingKey.DEBUG_MODE, checked)}
      ariaLabel={t('advanced.debugging.debugMode.label')}
    />
  );

  return (
    <SettingRow
      label={t('advanced.debugging.debugMode.label')}
      description={t('advanced.debugging.debugMode.description')}
      isOverridden={isOverridden(SettingKey.DEBUG_MODE)}
    >
      {isNotSet ? (
        <div className="flex items-center gap-2">
          <span className="text-xs text-text-tertiary italic">{t('advanced.debugging.debugMode.notSet')}</span>
          {toggle}
        </div>
      ) : toggle}
    </SettingRow>
  );
}
