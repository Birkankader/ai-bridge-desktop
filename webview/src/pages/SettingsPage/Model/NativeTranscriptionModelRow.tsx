import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { perProfile, useShownProfile } from './useShownProfile';
import { useProviderSave } from './useProviderSave';
import { Select } from '@/components/Select';

/**
 * Languages offered for speech, by ISO 639-1 code (Whisper's own list is longer; these are the ones
 * worth a line of their own). The names are the language's own, so they read the same in every
 * interface language.
 */
const LANGUAGES: readonly (readonly [string, string])[] = [
  ['tr', 'Türkçe'], ['en', 'English'], ['de', 'Deutsch'], ['fr', 'Français'], ['es', 'Español'],
  ['it', 'Italiano'], ['pt', 'Português'], ['nl', 'Nederlands'], ['ru', 'Русский'], ['uk', 'Українська'],
  ['ar', 'العربية'], ['fa', 'فارسی'], ['az', 'Azərbaycanca'], ['pl', 'Polski'], ['ja', '日本語'],
  ['ko', '한국어'], ['zh', '中文'],
];

/**
 * The model the composer's microphone sends speech to, and the language spoken into it. An empty
 * model box clears it, which takes the microphone away; the language left on "detect" lets the
 * model hear it.
 */
export const NativeTranscriptionModelRow = perProfile(function NativeTranscriptionModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useShownProfile();
  const save = useProviderSave();
  const language = data?.transcriptionLanguage ?? '';
  const known = LANGUAGES.some(([code]) => code === language);
  return <SettingRow stacked label={t('native.transcriptionModel')} description={t('native.transcriptionModelDescription')}>
    <div className="w-full">
      <ModelIdField label={t('native.transcriptionModel')} value={data?.transcriptionModel ?? ''}
        onSave={model => { void save.save({ transcriptionModel: model.trim() === '' ? null : model.trim() }); }} />
      <label className="mt-2 flex flex-wrap items-center gap-2 text-xs text-text-secondary">
        <span>{t('native.transcriptionLanguage')}</span>
        <Select
          ariaLabel={t('native.transcriptionLanguage')}
          value={language}
          onChange={next => { void save.save({ transcriptionLanguage: next === '' ? null : next }); }}
          options={[
            { value: '', label: t('native.transcriptionLanguageDetect') },
            ...(!known && language ? [{ value: language, label: language }] : []),
            ...LANGUAGES.map(([code, name]) => ({ value: code, label: name })),
          ]}
        />
      </label>
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.transcriptionModel')} onRetry={save.retry} />
    </div>
  </SettingRow>;
});
