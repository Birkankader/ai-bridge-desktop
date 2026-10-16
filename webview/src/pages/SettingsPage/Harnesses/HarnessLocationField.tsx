import { useEffect, useState } from 'react';
import { useTranslation } from '@/i18n';
import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';
import type { AcpHarnessId } from '@/shared';

/** `harnessPaths[harness]`: where to run it from when AI Bridge cannot find it on its own. Saved on blur. */
export function HarnessLocationField({ harness, onSaved }: { harness: AcpHarnessId; onSaved: () => void }) {
  const { t } = useTranslation('settings');
  const { scopeSettings, updateSetting } = useSettings();
  const paths = scopeSettings[SettingKey.HARNESS_PATHS] ?? {};
  const saved = paths[harness] ?? '';
  const [draft, setDraft] = useState(saved);
  useEffect(() => { setDraft(saved); }, [saved]);
  const inputId = `harness-location-${harness}`;

  const commit = async () => {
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
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => void commit()}
        onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        placeholder={t('harnesses.location.placeholder')}
        className="w-full min-w-0 rounded border border-border-default bg-surface-hover text-text-primary text-sm font-mono px-3 py-1.5 outline-none focus:border-accent-primary placeholder-text-tertiary"
      />
      <p className="mt-1 text-xs text-text-tertiary">
        {harness === 'deepseek' ? t('harnesses.location.sourceHint') : t('harnesses.location.hint')}
      </p>
    </div>
  );
}
