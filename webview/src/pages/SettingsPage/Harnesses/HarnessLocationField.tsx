import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import type { AcpHarnessId } from '@/shared';
import { GlobalOnlyNote } from '../common';

/**
 * `harnessPaths[harness]`: where to run it from when AI Bridge cannot find it on its own. Saved on blur.
 * Global-only (it names a program to run): "All projects" edits it, and "This project" shows the same
 * value read-only, with the note that says so and a way to the tab where it can be changed.
 */
export function HarnessLocationField({ harness, onSaved }: { harness: AcpHarnessId; onSaved: () => void }) {
  const { t } = useTranslation('settings');
  const { settings, updateSetting, scope } = useSettings();
  const readOnly = scope === 'project';
  const paths = settings[SettingKey.HARNESS_PATHS] ?? {};
  const saved = paths[harness] ?? '';
  const [draft, setDraft] = useState(saved);
  useEffect(() => { setDraft(saved); }, [saved]);
  const inputId = `harness-location-${harness}`;

  const commit = async () => {
    if (readOnly) return;
    const next = draft.trim();
    if (next === saved) return;
    await updateSetting(SettingKey.HARNESS_PATHS, { ...paths, [harness]: next || null });
    onSaved();
  };

  return (
    <div className="mt-3">
      <label htmlFor={inputId} className="block mb-1 text-xs text-text-secondary">{t('harnesses.location.label')}</label>
      <input
        id={inputId}
        type="text"
        value={draft}
        spellCheck={false}
        readOnly={readOnly}
        onChange={(e) => { if (!readOnly) setDraft(e.target.value); }}
        onBlur={() => void commit()}
        onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        placeholder={t('harnesses.location.placeholder')}
        className={`w-full min-w-0 rounded border border-border-control bg-surface-hover text-text-primary text-sm font-mono px-3 py-1.5 outline-none focus:border-accent-primary placeholder-text-tertiary ${readOnly ? 'cursor-not-allowed opacity-70' : ''}`}
      />
      <p className="mt-1 text-xs text-text-tertiary">
        {harness === 'deepseek' ? t('harnesses.location.sourceHint') : t('harnesses.location.hint')}
      </p>
      {readOnly && <GlobalOnlyNote />}
    </div>
  );
}
