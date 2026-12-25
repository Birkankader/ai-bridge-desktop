import { ScopedSwitch, SettingRow } from '../common';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/**
 * Folds long lines in diffs and tool input/output to the block's width rather
 * than scrolling them sideways (issue #179). Off by default: horizontal scroll
 * is what the transcript has always done, so wrapping is the deviation to opt
 * into, not the other way round.
 */
export function SoftWrapRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('appearance.softWrap.label')}
      description={t('appearance.softWrap.description')}
      isOverridden={isOverridden(SettingKey.SOFT_WRAP)}
    >
      <ScopedSwitch settingKey={SettingKey.SOFT_WRAP} label={t('appearance.softWrap.label')} />
    </SettingRow>
  );
}
