import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Seeds the editor-context chip at the start of a session (#237). Settable from
 * a browser too: the chip exists there as well.
 */
export function AttachEditorContextRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useSettings();
  // Only an explicit false disables it: anything unreadable leaves it on.
  const checked = scopeSettings[SettingKey.ATTACH_EDITOR_CONTEXT] !== false;

  return (
    <SettingRow
      label={t('ide.attachEditorContext.label')}
      description={t('ide.attachEditorContext.description')}
      isOverridden={isOverridden(SettingKey.ATTACH_EDITOR_CONTEXT)}
    >
      <ToggleSwitch
        checked={checked}
        onChange={(next) => updateSetting(SettingKey.ATTACH_EDITOR_CONTEXT, next)}
        ariaLabel={t('ide.attachEditorContext.label')}
      />
    </SettingRow>
  );
}
