import { Select } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import type { VoiceConfig } from '@/pages/VoiceControlPage/types';
import { SettingRow } from '../common';
import { MicrophoneChoice } from './MicrophoneChoice';
import { SpeechModels } from './SpeechModels';
import { useVoicePanel } from './useVoicePanel';
import { AboutRow, OnComputer, VoiceSetting } from './VoiceSetting';

/** How voice control hears the user: the microphone, their language and what writes the words down. */

/** The languages speech models read well, by their codes. */
const LANGUAGES = ['tr', 'en', 'de', 'fr', 'es', 'it', 'pt', 'nl', 'pl', 'ru', 'uk', 'ar', 'az', 'fa', 'hi', 'ja', 'ko', 'zh'];

export function VoiceMicrophoneRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.microphone')} description={t('settings.microphoneHint')}>
      {({ config, set }) => <MicrophoneChoice value={config.microphone} onChange={microphone => set({ microphone })} />}
    </VoiceSetting>
  );
}

export function VoiceLanguageRow() {
  const { t, i18n } = useTranslation('voice');
  const names = new Intl.DisplayNames([i18n.language], { type: 'language' });
  return (
    <VoiceSetting label={t('settings.language')} description={t('settings.languageHint')}>
      {({ config, set }) => (
        <Select ariaLabel={t('settings.language')} value={config.language} onChange={language => set({ language })}
          options={[
            { value: 'app', label: t('settings.languageApp') },
            { value: 'auto', label: t('settings.languageAuto') },
            ...LANGUAGES.map(code => ({ value: code, label: names.of(code) ?? code })),
          ]} />
      )}
    </VoiceSetting>
  );
}

/** Where speech becomes words, whether that works yet, and the models of this computer. */
export function VoiceSpeechRow() {
  const { t } = useTranslation('voice');
  const { data, config, saveProblem, set, run, install, remove } = useVoicePanel();
  if (!data || !config) return null;
  const { live, speechLocal, speechReady } = data.state;
  // What to do is said only where it can be done: the downloads stand below on this computer alone.
  const now = speechReady ? (speechLocal ? 'settings.speechNowLocal' : 'settings.speechNowProvider')
    : live ? 'settings.speechNowLive'
      : !speechLocal ? 'settings.speechMissingProvider'
        : data.speech.available && !isRemotePage() ? 'settings.speechMissingLocal' : 'settings.speechNone';
  return (
    <>
      <SettingRow label={t('settings.speech')} description={<AboutRow problem={saveProblem || data.speech.error || undefined}>{t(now)}</AboutRow>}>
        <OnComputer>
          <Select ariaLabel={t('settings.speech')} value={config.speech} onChange={speech => set({ speech: speech as VoiceConfig['speech'] })}
            options={(['auto', 'local', 'provider'] as const).map(id => ({ value: id, label: t(`settings.speech_${id}`) }))} />
        </OnComputer>
      </SettingRow>
      <SpeechModels engine={data.speech} local={speechLocal} chosen={data.state.speechModel}
        onUse={localModel => set({ localModel })}
        onInstall={model => void install(model).then(done => { if (done) set({ localModel: model }); })}
        onRemove={model => void run(() => remove(model))} />
    </>
  );
}
