import { SettingRow } from '../common';
import { NumberSettingInput } from './NumberSettingInput';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import {
  AUTO_SCROLL_THRESHOLD_DEFAULT,
  AUTO_SCROLL_THRESHOLD_MIN,
  AUTO_SCROLL_THRESHOLD_MAX,
  clampAutoScrollThreshold,
} from '@/utils/autoScroll';

/** How close to the bottom the chat must be to keep following new output. */
export function AutoScrollRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('appearance.scrolling.autoScrollThreshold.label')}
      description={t('appearance.scrolling.autoScrollThreshold.description', { value: AUTO_SCROLL_THRESHOLD_DEFAULT })}
      isOverridden={isOverridden(SettingKey.AUTO_SCROLL_THRESHOLD)}
    >
      <NumberSettingInput
        settingKey={SettingKey.AUTO_SCROLL_THRESHOLD}
        fallback={AUTO_SCROLL_THRESHOLD_DEFAULT}
        min={AUTO_SCROLL_THRESHOLD_MIN}
        max={AUTO_SCROLL_THRESHOLD_MAX}
        step={1}
        notSetPlaceholder={t('appearance.scrolling.autoScrollThreshold.notSetPlaceholder')}
        ariaLabel={t('appearance.scrolling.autoScrollThreshold.label')}
        parse={(text) => {
          const parsed = parseInt(text, 10);
          return Number.isInteger(parsed) ? clampAutoScrollThreshold(parsed) : null;
        }}
        className="w-24"
      />
    </SettingRow>
  );
}
