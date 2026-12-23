import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import type { SpeechModelName, VoiceConfig } from '@/pages/VoiceControlPage/types';
import { SettingRow, SettingSection } from '../common';
import { MicrophoneChoice } from './MicrophoneChoice';
import { useVoicePanel } from './useVoicePanel';

/** The languages speech models read well, by their codes. */
const LANGUAGES = ['tr', 'en', 'de', 'fr', 'es', 'it', 'pt', 'nl', 'pl', 'ru', 'uk', 'ar', 'az', 'fa', 'hi', 'ja', 'ko', 'zh'];

/** How speech becomes words: a provider's model, or an engine on this computer the user downloads. */
export function VoiceSpeechPanel() {
  const { t, i18n } = useTranslation('voice');
  const { data, config, problem, set, run, install, remove } = useVoicePanel();
  const speech = data?.speech;
  const installing = speech?.installing;
  const names = new Intl.DisplayNames([i18n.language], { type: 'language' });
  const shown = problem || speech?.error;
  const size = (bytes: number) => t('settings.megabytes', { size: Math.round(bytes / 1_000_000) });
  return (
    <SettingSection title={t('settings.speechTitle')} description={t('settings.speechAbout')}>
      {shown && <p role="alert" className="py-2 text-sm text-status-error">{shown}</p>}
      {config && speech && (
        <>
          <SettingRow label={t('settings.speech')} description={t(data.state.speechLocal ? 'settings.speechNowLocal' : 'settings.speechNowProvider')}>
            <Select ariaLabel={t('settings.speech')} value={config.speech} onChange={value => set({ speech: value as VoiceConfig['speech'] })}
              options={(['auto', 'local', 'provider'] as const).map(id => ({ value: id, label: t(`settings.speech_${id}`) }))} />
          </SettingRow>
          <MicrophoneChoice value={config.microphone} onChange={microphone => set({ microphone })} />
          <SettingRow label={t('settings.language')} description={t('settings.languageHint')}>
            <Select ariaLabel={t('settings.language')} value={config.language} onChange={value => set({ language: value })}
              options={[
                { value: 'app', label: t('settings.languageApp') },
                { value: 'auto', label: t('settings.languageAuto') },
                ...LANGUAGES.map(code => ({ value: code, label: names.of(code) ?? code })),
              ]} />
          </SettingRow>
          {!speech.available ? (
            <p className="py-3 text-sm text-text-secondary">{t('settings.engineNone')}</p>
          ) : speech.models.map(model => {
            const chosen = config.localModel === model.name;
            const ready = model.installed && speech.engine;
            return (
              <SettingRow key={model.name} label={t(`settings.model_${model.name}`)}
                description={(
                  <>
                    {t(`settings.model_${model.name}Hint`)} {size(model.size)}
                    {installing?.model === model.name && (
                      <progress className="mt-1 block w-full" value={installing.done} max={Math.max(1, installing.total)} aria-label={t('setup.download')} />
                    )}
                  </>
                )}>
                <div className="flex items-center gap-2">
                  {ready && (chosen
                    ? <span className="text-sm text-text-secondary">{t('settings.inUse')}</span>
                    : <Button size="sm" onClick={() => set({ localModel: model.name })}>{t('settings.use')}</Button>)}
                  {isRemotePage() ? null : ready
                    ? <Button variant="quiet" size="sm" disabled={Boolean(installing)} onClick={() => void run(() => remove(model.name))}>{t('settings.remove')}</Button>
                    : (
                      <Button size="sm" disabled={Boolean(installing)} onClick={() => void install(model.name).then(() => set({ localModel: model.name as SpeechModelName }))}>
                        {t('setup.download')}
                      </Button>
                    )}
                </div>
              </SettingRow>
            );
          })}
        </>
      )}
    </SettingSection>
  );
}
