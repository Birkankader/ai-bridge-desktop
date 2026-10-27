import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Whether Alt+K in the editor also moves focus to the chat input. */
export function FocusInputRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useSettings();

  return (
    <SettingRow
      label={t('ide.focusInputOnEditorContext.label')}
      description={t('ide.focusInputOnEditorContext.description')}
      isOverridden={isOverridden(SettingKey.FOCUS_INPUT_ON_EDITOR_CONTEXT)}
    >
      <ToggleSwitch
        checked={scopeSettings[SettingKey.FOCUS_INPUT_ON_EDITOR_CONTEXT] ?? true}
        onChange={(next) => updateSetting(SettingKey.FOCUS_INPUT_ON_EDITOR_CONTEXT, next)}
        ariaLabel={t('ide.focusInputOnEditorContext.label')}
      />
    </SettingRow>
  );
}
