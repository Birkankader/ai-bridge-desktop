import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import { useTranslation, UNSET_UI_LANGUAGE } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

const NOT_SET_VALUE = '__NOT_SET__';
const LANGUAGE_OPTIONS = [
  { value: 'english', label: 'English' },
  { value: 'turkish', label: 'Türkçe' },
] as const;


export function UiLanguageRow() {
  const { t } = useTranslation('settings');
  const isOverridden = useIsOverriddenByProject();
  const inheritLabel = useInheritLabel();
  const { settings, scopeSettings, updateSetting, scope, resetToGlobal } = useSettings();
  const rawUiLanguage = scopeSettings.uiLanguage as string | undefined;
  const isUiNotSet = rawUiLanguage === undefined && scope === 'project';
  // Interface language is Turkish when unset (does not follow the response language).
  const currentUiLanguage = isUiNotSet ? NOT_SET_VALUE : ((rawUiLanguage as string) ?? UNSET_UI_LANGUAGE);

  const inEffect = settings.uiLanguage ?? UNSET_UI_LANGUAGE;
  const nameInEffect = LANGUAGE_OPTIONS.find(({ value }) => value === inEffect)?.label ?? inEffect;
  const languageOptions: SelectOption[] = [
    ...(scope === 'project'
      ? [{ value: NOT_SET_VALUE, label: inheritLabel(isUiNotSet, nameInEffect) }]
      : []),
    ...LANGUAGE_OPTIONS.map((opt) => ({ value: opt.value, label: opt.label })),
  ];

  return (
        <SettingRow
          label={t('general.uiLanguage.label')}
          description={t('general.uiLanguage.description')}
          isOverridden={isOverridden(SettingKey.UI_LANGUAGE)}
        >
          <Select
            value={currentUiLanguage}
            options={languageOptions}
            ariaLabel={t('general.uiLanguage.label')}
            onChange={(value) => {
              if (value === NOT_SET_VALUE) {
                resetToGlobal(SettingKey.UI_LANGUAGE);
                return;
              }
              updateSetting(SettingKey.UI_LANGUAGE, value);
            }}
          />
        </SettingRow>

  );
}
