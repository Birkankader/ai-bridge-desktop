import { Select } from '@/components/Select';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { MOUSE_LEVELS, VOICE_MODES, type VoiceMode } from '@/pages/VoiceControlPage/types';
import { SavedField } from './SavedField';
import { VoiceChoice } from './VoiceChoice';
import { VoiceSetting } from './VoiceSetting';

/** How voice control works for the user: what it may do by itself, and what stops it. */

export function VoiceModeRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('mode.label')} description={({ config }) => t(`mode.${config.mode}Hint`)}>
      {({ config, set }) => (
        <Select ariaLabel={t('mode.label')} value={config.mode} onChange={mode => set({ mode: mode as VoiceMode })}
          options={VOICE_MODES.map(id => ({ value: id, label: t(`mode.${id}`) }))} />
      )}
    </VoiceSetting>
  );
}

export function VoiceSpeakRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.speak')} description={t('settings.speakHint')}>
      {({ config, set }) => <ToggleSwitch checked={config.speak} ariaLabel={t('settings.speak')} onChange={speak => set({ speak })} />}
    </VoiceSetting>
  );
}

export function VoiceWakeWordRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.wakeWord')} description={t('settings.wakeWordHint')}>
      {({ config, set }) => (
        <SavedField value={config.wakeWord} maxLength={40} ariaLabel={t('settings.wakeWord')} placeholder={t('settings.wakeWordNone')}
          onSave={wakeWord => set({ wakeWord })} />
      )}
    </VoiceSetting>
  );
}

export function VoiceConfirmRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.confirmByVoice')} description={t('settings.confirmByVoiceHint')}>
      {({ config, set }) => <ToggleSwitch checked={config.confirmByVoice} ariaLabel={t('settings.confirmByVoice')} onChange={confirmByVoice => set({ confirmByVoice })} />}
    </VoiceSetting>
  );
}

export function VoiceResumeRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.resume')} description={t('settings.resumeHint')}>
      {({ config, set }) => <ToggleSwitch checked={config.resumeAfterUser} ariaLabel={t('settings.resume')} onChange={resumeAfterUser => set({ resumeAfterUser })} />}
    </VoiceSetting>
  );
}

export function VoiceMouseRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.mouse')} description={t('settings.mouseHint')}>
      {({ config, set }) => <VoiceChoice name="mouse" known={MOUSE_LEVELS} value={config.mouseSensitivity} onChange={mouseSensitivity => set({ mouseSensitivity })} />}
    </VoiceSetting>
  );
}

export function VoiceClapRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.clapStop')} description={t('settings.clapStopHint')}>
      {({ config, set }) => <ToggleSwitch checked={config.clapStop} ariaLabel={t('settings.clapStop')} onChange={clapStop => set({ clapStop })} />}
    </VoiceSetting>
  );
}

export function VoicePaceRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.calm')} description={t('settings.calmHint')}>
      {({ config, set }) => <ToggleSwitch checked={config.pace === 'calm'} ariaLabel={t('settings.calm')} onChange={calm => set({ pace: calm ? 'calm' : 'fast' })} />}
    </VoiceSetting>
  );
}

export function VoiceDisplayRow() {
  const { t } = useTranslation('voice');
  return (
    <VoiceSetting label={t('settings.display')} description={t('settings.displayHint')}>
      {({ config, set }) => (
        <Select ariaLabel={t('settings.display')} value={String(config.display)} onChange={display => set({ display: Number(display) })}
          options={[...new Set([0, 1, 2, 3, config.display])].map(id => ({ value: String(id), label: id === 0 ? t('settings.displayWindow') : t('settings.displayNumber', { number: id }) }))} />
      )}
    </VoiceSetting>
  );
}
