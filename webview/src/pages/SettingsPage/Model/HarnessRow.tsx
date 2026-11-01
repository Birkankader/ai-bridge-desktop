import { SettingRow } from '../common';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { HARNESS_IDS, HARNESS_LABELS, isAcpHarness, isHarnessId } from '@/shared';

const HARNESS_OPTIONS: SelectOption[] = HARNESS_IDS.map((id) => ({ value: id, label: HARNESS_LABELS[id] }));

/**
 * Which agent runs new chats: the built-in runtime (the default), Claude Code,
 * or a harness the backend drives over ACP (`opencode acp`, `dsh --profile acp`).
 * Existing chats keep the agent they started with — the backend resolves that
 * from where the transcript lives.
 */
export function HarnessRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scopeSettings, settings, updateSetting } = useSettings();
  const { t } = useTranslation('settings');
  // The scope's own value when it names one, else the effective value the core
  // read (a legacy settings file without the key means Claude Code; a clean
  // install means the built-in agent). Never the webview's own default here.
  const harness = scopeSettings[SettingKey.HARNESS] ?? settings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];

  return (
    <SettingRow
      label={t('cli.harness.defaultAgent')}
      description={isAcpHarness(harness)
        ? t('cli.harness.externalNote', { harness: HARNESS_LABELS[harness] })
        : harness === 'native' ? t('native.harnessDescription') : t('cli.harness.description')}
      isOverridden={isOverridden(SettingKey.HARNESS)}
    >
      <Select
        value={harness}
        options={HARNESS_OPTIONS}
        ariaLabel={t('cli.harness.defaultAgent')}
        onChange={(value) => { if (isHarnessId(value)) updateSetting(SettingKey.HARNESS, value); }}
        className="bg-surface-overlay border border-border-default rounded-lg px-3 py-1.5 text-sm text-text-primary"
      />
    </SettingRow>
  );
}
