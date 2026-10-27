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

/**
 * Models that do not read images. Their images (and computer-use screenshots)
 * go as a text description the backend makes: OCR text, layout and colors.
 * Saved on blur, as a list; `*` in an entry matches anything.
 */
export function TextOnlyModelsRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scopeSettings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  const stored = (scopeSettings[SettingKey.TEXT_ONLY_MODELS] as string[] | undefined) ?? DEFAULT_SETTINGS[SettingKey.TEXT_ONLY_MODELS];
  const storedText = stored.join(', ');
  const [draft, setDraft] = useState(storedText);

  useEffect(() => {
    setDraft(storedText);
  }, [storedText]);

  const commit = () => {
    const next = parseModelList(draft);
    if (next.join(', ') === storedText) return;
    void updateSetting(SettingKey.TEXT_ONLY_MODELS, next);
  };

  return (
    <SettingRow
      label={t('general.textOnlyModels.label')}
      description={t('general.textOnlyModels.description')}
      isOverridden={isOverridden(SettingKey.TEXT_ONLY_MODELS)}
    >
      <input
        type="text"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }}
        placeholder={t('general.textOnlyModels.placeholder')}
        aria-label={t('general.textOnlyModels.label')}
        className="w-48 bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary placeholder-text-tertiary"
      />
    </SettingRow>
  );
}
