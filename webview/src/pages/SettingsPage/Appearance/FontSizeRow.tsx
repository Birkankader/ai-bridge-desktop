import { SettingRow } from '../common';
import { NumberSettingInput } from './NumberSettingInput';
import { SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

export function FontSizeRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');

  return (
    <SettingRow
      label={t('appearance.theme.fontSize.label')}
      description={t('appearance.theme.fontSize.description')}
      isOverridden={isOverridden(SettingKey.FONT_SIZE)}
    >
      <NumberSettingInput
        settingKey={SettingKey.FONT_SIZE}
        fallback={13}
        min={8}
        max={32}
        step={1}
        notSetPlaceholder={t('appearance.theme.fontSize.notSetPlaceholder')}
        ariaLabel={t('appearance.theme.fontSize.label')}
        parse={(text) => {
          const parsed = parseInt(text, 10);
          return Number.isInteger(parsed) ? parsed : null;
        }}
        className="w-20"
      />
    </SettingRow>
  );
}
