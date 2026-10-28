import { SettingRow } from '../common';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useSettings } from '@/contexts/SettingsContext';
import { useAutoOpenDiffEnabled } from '@/hooks/useAutoOpenDiffEnabled';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/**
 * Whether the review of a proposed edit opens on its own. First in its group,
 * because it decides whether the rows after it describe something that happens
 * unprompted or only on a click. Off is not a loss of the review: the change is
 * still stored and the prompt still links to it (#349).
 */
export function DiffAutoOpenRow() {
  const { t } = useTranslation('settings');
  const { updateSetting } = useSettings();
  const autoOpen = useAutoOpenDiffEnabled();

  return (
    <SettingRow label={t('diffView.autoOpen.label')} description={t('diffView.autoOpen.description')}>
      <ToggleSwitch
        checked={autoOpen}
        onChange={(checked) => updateSetting(SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION, checked)}
        ariaLabel={t('diffView.autoOpen.label')}
      />
    </SettingRow>
  );
}
