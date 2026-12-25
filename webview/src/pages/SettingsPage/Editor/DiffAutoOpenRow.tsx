import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Whether the review of a proposed edit opens on its own. First in its group,
 * because it decides whether the rows after it describe something that happens
 * unprompted or only on a click. Off is not a loss of the review: the change is
 * still stored and the prompt still links to it (#349).
 */
export function DiffAutoOpenRow() {
  const { t } = useTranslation('settings');
  const isOverridden = useIsOverriddenByProject();

  return (
    <SettingRow
      label={t('diffView.autoOpen.label')}
      description={t('diffView.autoOpen.description')}
      isOverridden={isOverridden(SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION)}
    >
      <ScopedSwitch settingKey={SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION} label={t('diffView.autoOpen.label')} />
    </SettingRow>
  );
}
