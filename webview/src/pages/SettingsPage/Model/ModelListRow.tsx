import { useEffect, useState } from 'react';
import { SettingRow } from '../common';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** "glm-5.3-flash, glm-*" → ['glm-5.3-flash', 'glm-*'] */
export function parseModelList(text: string): string[] {
  return [...new Set(text.split(',').map(entry => entry.trim()).filter(Boolean))];
}

type ModelListKey = SettingKey.TEXT_ONLY_MODELS | SettingKey.CHAT_COMPLETIONS_IMAGE_MODELS;

/**
 * A setting that lists model ids, typed as one comma-separated line. Saved on
 * blur, as a list; `*` in an entry matches anything.
 */
export function ModelListRow({ settingKey, label, description, placeholder }: {
  settingKey: ModelListKey;
  label: string;
  description: string;
  placeholder: string;
}) {
  const isOverridden = useIsOverriddenByProject();
  const { scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const stored = (scopeSettings[settingKey] as string[] | undefined) ?? DEFAULT_SETTINGS[settingKey];
  const storedText = stored.join(', ');
  const [draft, setDraft] = useState(storedText);

  useEffect(() => {
    setDraft(storedText);
  }, [storedText]);

  const commit = () => {
    const next = parseModelList(draft);
    if (next.join(', ') === storedText) return;
    void updateSetting(settingKey, next);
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
        placeholder={t(placeholder)}
        aria-label={t(label)}
        className="w-full bg-surface-overlay border border-border-control rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
      />
    </SettingRow>
  );
}
