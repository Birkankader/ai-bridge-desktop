import { SettingRow } from '../common';
import { NumberSettingInput } from './NumberSettingInput';
import { SettingKey, LINE_HEIGHT_DEFAULT, LINE_HEIGHT_MIN, LINE_HEIGHT_MAX, LINE_HEIGHT_STEP } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

export function LineSpacingRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('appearance.theme.lineSpacing.label')}
      description={t('appearance.theme.lineSpacing.description')}
      isOverridden={isOverridden(SettingKey.LINE_HEIGHT)}
    >
      <NumberSettingInput
        settingKey={SettingKey.LINE_HEIGHT}
        fallback={LINE_HEIGHT_DEFAULT}
        min={LINE_HEIGHT_MIN}
        max={LINE_HEIGHT_MAX}
        step={LINE_HEIGHT_STEP}
        notSetPlaceholder={t('appearance.theme.lineSpacing.notSetPlaceholder')}
        ariaLabel={t('appearance.theme.lineSpacing.label')}
        parse={(text) => {
          const parsed = parseFloat(text);
          return Number.isFinite(parsed) ? parsed : null;
        }}
        className="w-20"
      />
    </SettingRow>
  );
}
