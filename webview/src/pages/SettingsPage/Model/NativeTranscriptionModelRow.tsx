import { useTranslation } from '@/i18n';
import { SettingRow, SettingSaveStatus } from '../common';
import { ModelIdField } from './ModelIdField';
import { useNativeProvider } from './useNativeProvider';
import { useProviderSave } from './useProviderSave';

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
export function NativeTranscriptionModelRow() {
  const { t } = useTranslation('settings');
  const { data } = useNativeProvider();
  const save = useProviderSave();
  const language = data?.transcriptionLanguage ?? '';
  const known = LANGUAGES.some(([code]) => code === language);
  return <SettingRow stacked label={t('native.transcriptionModel')} description={t('native.transcriptionModelDescription')}>
    <div className="w-full">
      <ModelIdField label={t('native.transcriptionModel')} value={data?.transcriptionModel ?? ''}
        onSave={model => { void save.save({ transcriptionModel: model.trim() === '' ? null : model.trim() }); }} />
      <label className="mt-2 flex flex-wrap items-center gap-2 text-xs text-text-secondary">
        <span>{t('native.transcriptionLanguage')}</span>
        <select
          aria-label={t('native.transcriptionLanguage')}
          value={language}
          onChange={event => { void save.save({ transcriptionLanguage: event.target.value === '' ? null : event.target.value }); }}
          className="rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 text-sm text-text-primary"
        >
          <option value="">{t('native.transcriptionLanguageDetect')}</option>
          {!known && language && <option value={language}>{language}</option>}
          {LANGUAGES.map(([code, name]) => <option key={code} value={code}>{name}</option>)}
        </select>
      </label>
      <SettingSaveStatus state={save.state} detail={save.detail} label={t('native.transcriptionModel')} onRetry={save.retry} />
    </div>
  </SettingRow>;
}
