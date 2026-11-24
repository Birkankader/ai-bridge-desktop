import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';

/** ".env, *.pem,  secrets/** " → ['.env', '*.pem', 'secrets/**'], each once. */
export function parsePatternList(text: string): string[] {
  return [...new Set(text.split(',').map(entry => entry.trim()).filter(Boolean))];
}

/**
 * The files the built-in agent's file tools never read, list, search, index or edit, as patterns
 * in the shape of `.gitignore` lines, typed as one comma-separated line and saved on blur. Only
 * the global file counts, so a repository cannot narrow or widen it.
 */
export function ReadDenyRow() {
  const { scope, scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const global = scope === 'project' ? settings : scopeSettings;
  const stored = (global[SettingKey.NATIVE_READ_DENY] as string[] | undefined) ?? DEFAULT_SETTINGS[SettingKey.NATIVE_READ_DENY];
  const storedText = stored.join(', ');
  const [draft, setDraft] = useState(storedText);
  useEffect(() => { setDraft(storedText); }, [storedText]);
  const harness = scope === 'project'
    ? settings[SettingKey.HARNESS]
    : scopeSettings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const disabled = harness !== 'native' || scope === 'project';
  const description = harness !== 'native'
    ? t('general.commandSandbox.builtInOnly')
    : scope === 'project' ? t('native.computerUseGlobalOnly') : t('permissions.readDeny.description');

  const commit = () => {
    const next = parsePatternList(draft);
    if (next.join(', ') === storedText) return;
    void updateSetting(SettingKey.NATIVE_READ_DENY, next);
  };

  return (
    <SettingRow label={t('permissions.readDeny.label')} description={description} stacked>
      <input
        type="text"
        value={draft}
        disabled={disabled}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => { if (event.key === 'Enter') event.currentTarget.blur(); }}
        placeholder={t('permissions.readDeny.placeholder')}
        aria-label={t('permissions.readDeny.label')}
        spellCheck={false}
        className="w-full rounded-lg border border-border-control bg-surface-overlay px-3 py-1.5 font-mono text-sm text-text-primary placeholder-text-tertiary disabled:opacity-60"
      />
    </SettingRow>
  );
}
