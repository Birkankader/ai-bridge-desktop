import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { isMac } from '@/config/environment';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** Whether Enter sends or adds a line, with Ctrl/Cmd+Enter doing the other. */
export function SendKeyRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { scopeSettings } = useSettings();
  const save = useSaveSetting();
  // Only the label differs per platform: the handler accepts ctrlKey || metaKey.
  const label = t('general.useCtrlEnterToSend.label', { modifier: isMac() ? 'Cmd' : 'Ctrl' });

  return (
    <SettingRow
      label={label}
      description={t('general.useCtrlEnterToSend.description')}
      isOverridden={isOverridden(SettingKey.USE_CTRL_ENTER_TO_SEND)}
    >
      <SavedToggle
        value={scopeSettings[SettingKey.USE_CTRL_ENTER_TO_SEND] ?? false}
        onSave={(checked) => save(SettingKey.USE_CTRL_ENTER_TO_SEND, checked)}
        label={label}
      />
    </SettingRow>
  );
}
