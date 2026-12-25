import { useState } from 'react';
import { MessageType, type NativeMemoryView } from '@/shared';
import { useTranslation } from '@/i18n';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { Select } from '@/components/Select';
import { SettingRow } from '../../common';
import { heading, type RunMemory } from './shared';

/** What the core uses when the file names no ceiling. */
export const DEFAULT_PROMPT_BYTES = 8192;
const CHOICES = [4096, 8192, 16384, 32768, 65536];

interface Props {
  view: NativeMemoryView;
  run: RunMemory;
}

/**
 * How memory behaves: whether the app saves a note by itself, whether the side model words it, whether
 * it learns from corrections and struggles, and how much of memory a chat carries at its start. Each
 * control saves when it changes.
 */
export function MemoryOptions({ view, run }: Props) {
  const { t } = useTranslation('settings');
  // Each control has its own flag, so one save in flight does not lock the others.
  const [saving, setSaving] = useState<string | null>(null);
  const save = (name: string, payload: Record<string, unknown>) => {
    setSaving(name);
    void run(MessageType.UPDATE_NATIVE_MEMORY, payload).finally(() => setSaving(null));
  };
  const capture = view.capture ?? true;
  const refine = view.refine ?? true;
  const curate = view.curate ?? true;
  const promptBytes = view.promptBytes ?? DEFAULT_PROMPT_BYTES;
  // A ceiling set by hand in the file is listed too, so the select shows what is in force.
  const sizes = CHOICES.includes(promptBytes) ? CHOICES : [...CHOICES, promptBytes].sort((a, b) => a - b);
  const kib = (bytes: number) => t('memory.kib', { size: Math.round((bytes / 1024) * 10) / 10 });
  return (
    <section data-memory-options aria-label={t('memory.optionsTitle')}>
      <h3 className={heading}>{t('memory.optionsTitle')}</h3>
      <SettingRow label={t('memory.capture')} description={t('memory.captureDescription')}>
        <ToggleSwitch
          checked={capture}
          disabled={saving === 'capture'}
          ariaLabel={t('memory.capture')}
          onChange={(value) => save('capture', { capture: value })}
        />
      </SettingRow>
      <SettingRow label={t('memory.refine')} description={t('memory.refineDescription')}>
        <ToggleSwitch
          checked={capture && refine}
          disabled={!capture || saving === 'refine'}
          ariaLabel={t('memory.refine')}
          onChange={(value) => save('refine', { refine: value })}
        />
      </SettingRow>
      <SettingRow label={t('memory.curate')} description={t('memory.curateDescription')}>
        <ToggleSwitch
          checked={capture && curate}
          disabled={!capture || saving === 'curate'}
          ariaLabel={t('memory.curate')}
          onChange={(value) => save('curate', { curate: value })}
        />
      </SettingRow>
      <SettingRow label={t('memory.promptBytes')} description={t('memory.promptBytesDescription')}>
        <Select
          value={String(promptBytes)}
          ariaLabel={t('memory.promptBytes')}
          disabled={saving === 'promptBytes'}
          options={sizes.map(bytes => ({ value: String(bytes), label: kib(bytes) }))}
          onChange={(value) => { if (Number(value) !== promptBytes) save('promptBytes', { promptBytes: Number(value) }); }}
        />
      </SettingRow>
    </section>
  );
}
