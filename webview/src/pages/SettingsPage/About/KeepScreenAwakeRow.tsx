import { SettingRow } from '../common';
import { SavedToggle } from '../common/SavedToggle';
import { useSaveSetting } from '../common/useSaveSetting';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether keeping the computer awake (`keepAwake`) also keeps the display on and the screen from
 * locking on its own. Off unless turned on; it holds nothing by itself. Global only, like
 * `keepAwake`, and the core takes a change at once.
 */
export function KeepScreenAwakeRow() {
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const label = t('general.keepScreenAwake.label');

  return (
    <SettingRow label={label} description={t('general.keepScreenAwake.description')}>
      <SavedToggle
        value={settings[SettingKey.KEEP_SCREEN_AWAKE] === true}
        onSave={(checked) => save(SettingKey.KEEP_SCREEN_AWAKE, checked)}
        label={label}
      />
    </SettingRow>
  );
}
