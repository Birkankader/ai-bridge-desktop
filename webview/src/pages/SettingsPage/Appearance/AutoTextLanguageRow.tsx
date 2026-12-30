import { SettingRow } from '../common';
import { useSaveSetting } from '../common/useSaveSetting';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { DEFAULT_SETTINGS, SettingKey, type AutoTextLanguage } from '@/types/settings';

/** Each language by its own name, as the interface language's row has them. */
const OPTIONS: SelectOption[] = [
  { value: 'english', label: 'English' },
  { value: 'turkish', label: 'Türkçe' },
];

/**
 * The language of what the app writes by itself: the summaries and reply drafts of the Mail page and the notes the
 * built-in agent's memory learns. Turkish unless changed, also under an English interface. Global
 * only; what is already written keeps its language.
 */
export function AutoTextLanguageRow() {
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const save = useSaveSetting();
  const stored = settings[SettingKey.AUTO_TEXT_LANGUAGE];
  const value = OPTIONS.some((option) => option.value === stored)
    ? stored
    : DEFAULT_SETTINGS[SettingKey.AUTO_TEXT_LANGUAGE];

  return (
    <SettingRow label={t('general.autoTextLanguage.label')} description={t('general.autoTextLanguage.description')}>
      <Select
        ariaLabel={t('general.autoTextLanguage.label')}
        value={value}
        onChange={(next) => void save(SettingKey.AUTO_TEXT_LANGUAGE, next as AutoTextLanguage)}
        options={OPTIONS}
      />
    </SettingRow>
  );
}
