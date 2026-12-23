import { useState } from 'react';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useTranslation } from '@/i18n';
import { hasVoiceControl, openVoiceControl } from '@/pages/VoiceControlPage/openVoiceControl';
import { MARK_COLOURS, MARK_SIZES, MOUSE_LEVELS, VOICE_MODES, VOICE_PLACES, VOICE_SKINS, type VoiceMode } from '@/pages/VoiceControlPage/types';
import { SettingRow, SettingSection } from '../common';
import { SavedField } from './SavedField';
import { useVoicePanel } from './useVoicePanel';

/** The keys of [event] as the core names a shortcut, or null while only modifiers are down. */
export function shortcutOf(event: Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'altKey' | 'shiftKey' | 'metaKey'>): string | null {
  const key = /^Key([A-Z])$/.exec(event.code)?.[1] ?? /^Digit(\d)$/.exec(event.code)?.[1]
    ?? /^(F\d{1,2})$/.exec(event.code)?.[1] ?? (event.code === 'Space' ? 'Space' : null);
  if (!key || !(event.ctrlKey || event.altKey || event.metaKey)) return null;
  return [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Win', key].filter(Boolean).join('+');
}

function ShortcutField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const { t } = useTranslation('voice');
  const [waiting, setWaiting] = useState(false);
  return (
    <div className="flex items-center gap-2">
      <button
        type="button"
        className="min-w-[128px] rounded border border-border-control bg-surface-overlay px-3 py-1 text-center font-mono text-sm"
        aria-label={t('settings.shortcut')}
        onClick={() => setWaiting(true)}
        onBlur={() => setWaiting(false)}
        onKeyDown={event => {
          if (!waiting) return;
          if (event.key === 'Tab') return;
          event.preventDefault();
          event.stopPropagation();
          if (event.key === 'Escape') { setWaiting(false); return; }
          const keys = shortcutOf(event.nativeEvent);
          if (keys) { setWaiting(false); onChange(keys); }
        }}
      >
        {waiting ? t('settings.shortcutPress') : value || t('settings.shortcutNone')}
      </button>
      {value && <Button variant="quiet" size="sm" onClick={() => onChange('')}>{t('settings.shortcutClear')}</Button>}
    </div>
  );
}

/** One of a few known values, each named `settings.<name>_<value>`. */
function Choice<T extends string>({ name, known, value, onChange }: { name: 'mouse' | 'skin' | 'place' | 'markSize' | 'markColour'; known: readonly T[]; value: T; onChange: (value: T) => void }) {
  const { t } = useTranslation('voice');
  return (
    <Select ariaLabel={t(`settings.${name}`)} value={value} onChange={chosen => onChange(chosen as T)}
      options={known.map(id => ({ value: id, label: t(`settings.${name}_${id}` as 'settings.skin_app') }))} />
  );
}

/** Voice control itself: opening it, what it may do by itself, and how it listens and answers. */
export function VoiceControlPanel() {
  const { t } = useTranslation('voice');
  const { data, config, problem, set } = useVoicePanel();
  const shown = problem || data?.notice || data?.shortcutError;
  return (
    <SettingSection title={t('title')} titleAction={hasVoiceControl() && (
      <Button variant="primary" size="sm" onClick={openVoiceControl}>{t('settings.open')}</Button>
    )} description={t('settings.about')}>
      {shown && <p role="alert" className="py-2 text-sm text-status-error">{shown}</p>}
      {!hasVoiceControl() && <p className="py-2 text-sm text-text-secondary">{t('settings.windowsOnly')}</p>}
      {config && (
        <>
          <SettingRow label={t('settings.shortcut')} description={t('settings.shortcutHint')}>
            <ShortcutField value={config.shortcut} onChange={shortcut => set({ shortcut })} />
          </SettingRow>
          <SettingRow label={t('mode.label')} description={t(`mode.${config.mode}Hint`)}>
            <Select ariaLabel={t('mode.label')} value={config.mode} onChange={mode => set({ mode: mode as VoiceMode })}
              options={VOICE_MODES.map(id => ({ value: id, label: t(`mode.${id}`) }))} />
          </SettingRow>
          <SettingRow label={t('settings.confirmByVoice')} description={t('settings.confirmByVoiceHint')}>
            <ToggleSwitch checked={config.confirmByVoice} ariaLabel={t('settings.confirmByVoice')} onChange={confirmByVoice => set({ confirmByVoice })} />
          </SettingRow>
          <SettingRow label={t('settings.resume')} description={t('settings.resumeHint')}>
            <ToggleSwitch checked={config.resumeAfterUser} ariaLabel={t('settings.resume')} onChange={resumeAfterUser => set({ resumeAfterUser })} />
          </SettingRow>
          <SettingRow label={t('settings.mouse')} description={t('settings.mouseHint')}>
            <Choice name="mouse" known={MOUSE_LEVELS} value={config.mouseSensitivity} onChange={mouseSensitivity => set({ mouseSensitivity })} />
          </SettingRow>
          <SettingRow label={t('settings.display')} description={t('settings.displayHint')}>
            <Select ariaLabel={t('settings.display')} value={String(config.display)} onChange={display => set({ display: Number(display) })}
              options={[...new Set([0, 1, 2, 3, config.display])].map(id => ({ value: String(id), label: id === 0 ? t('settings.displayWindow') : t('settings.displayNumber', { number: id }) }))} />
          </SettingRow>
          <SettingRow label={t('settings.clapStop')} description={t('settings.clapStopHint')}>
            <ToggleSwitch checked={config.clapStop} ariaLabel={t('settings.clapStop')} onChange={clapStop => set({ clapStop })} />
          </SettingRow>
          <SettingRow label={t('settings.calm')} description={t('settings.calmHint')}>
            <ToggleSwitch checked={config.pace === 'calm'} ariaLabel={t('settings.calm')} onChange={calm => set({ pace: calm ? 'calm' : 'fast' })} />
          </SettingRow>
          <SettingRow label={t('settings.speak')} description={t('settings.speakHint')}>
            <ToggleSwitch checked={config.speak} ariaLabel={t('settings.speak')} onChange={speak => set({ speak })} />
          </SettingRow>
          <SettingRow label={t('settings.skin')} description={t('settings.skinHint')}>
            <Choice name="skin" known={VOICE_SKINS} value={config.skin} onChange={skin => set({ skin })} />
          </SettingRow>
          <SettingRow label={t('settings.place')} description={t('settings.placeHint')}>
            <Choice name="place" known={VOICE_PLACES} value={config.place} onChange={place => set({ place })} />
          </SettingRow>
          <SettingRow label={t('settings.markSize')} description={t('settings.markSizeHint')}>
            <Choice name="markSize" known={MARK_SIZES} value={config.markSize} onChange={markSize => set({ markSize })} />
          </SettingRow>
          <SettingRow label={t('settings.markColour')}>
            <Choice name="markColour" known={MARK_COLOURS} value={config.markColour} onChange={markColour => set({ markColour })} />
          </SettingRow>
          <SettingRow label={t('settings.wakeWord')} description={t('settings.wakeWordHint')}>
            <SavedField value={config.wakeWord} maxLength={40} ariaLabel={t('settings.wakeWord')} placeholder={t('settings.wakeWordNone')} onSave={wakeWord => set({ wakeWord })} />
          </SettingRow>
        </>
      )}
    </SettingSection>
  );
}
