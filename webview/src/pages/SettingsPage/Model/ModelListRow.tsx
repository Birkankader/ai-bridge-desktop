import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** "my-model, my-*" → ['my-model', 'my-*'] */
export function parseModelList(text: string): string[] {
  return [...new Set(text.split(',').map(entry => entry.trim()).filter(Boolean))];
}

type ModelListKey = SettingKey.TEXT_ONLY_MODELS | SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS;

/**
 * A setting that lists model ids, typed as one comma-separated line. Saved on
 * blur, as a list; `*` in an entry matches anything. A project without a list of
 * its own shows the one for all projects in grey, and emptying its field goes
 * back to that one.
 */
export function ModelListRow({ settingKey, label, description, placeholder }: {
  settingKey: ModelListKey;
  label: string;
  description: string;
  placeholder: string;
}) {
  const isOverridden = useIsOverriddenByProject();
  const { scope, settings, scopeSettings, updateSetting, resetToGlobal } = useSettings();
  const { t } = useTranslation('settings');
  const own = scopeSettings[settingKey];
  const inProject = scope === 'project';
  const storedText = (own ?? (inProject ? [] : DEFAULT_SETTINGS[settingKey])).join(', ');
  const inherited = inProject && own === undefined ? (settings[settingKey] ?? []).join(', ') : '';
  const [draft, setDraft] = useState(storedText);

  useEffect(() => {
    setDraft(storedText);
  }, [storedText]);

  const commit = () => {
    const next = parseModelList(draft);
    if (next.join(', ') === storedText) return;
    if (inProject && next.length === 0) void resetToGlobal(settingKey);
    else void updateSetting(settingKey, next);
  };

  return (
    <SettingRow
      label={t(label)}
      description={t(description)}
      isOverridden={isOverridden(settingKey)}
      stacked
    >
      <input
        type="text"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        placeholder={inherited || t(placeholder)}
        aria-label={t(label)}
        className="w-full bg-surface-overlay border border-border-control rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
      />
    </SettingRow>
  );
}
