import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';
import { useOfferedAgents } from '@/hooks/useHarnessStatuses';
import { HARNESS_LABELS, isAcpHarness, isHarnessId, type HarnessId } from '@/shared';

/**
 * Which agent runs new chats: the built-in runtime (the default), Claude Code,
 * or a harness the backend drives over ACP (`opencode acp`, `dsh --profile acp`, `codex-acp`).
 * Existing chats keep the agent they started with — the backend resolves that
 * from where the transcript lives.
 *
 * It offers the agents found on this computer. The configured one is always offered, also when
 * it is not found, and then says so; the setting is never rewritten for it. A project follows the
 * agent of all projects until it names one, and can go back to following it.
 */
export function HarnessRow() {
  const isOverridden = useIsOverriddenByProject();
  const { scope, scopeSettings, settings, updateSetting, resetToGlobal } = useSettings();
  const { t } = useTranslation('settings');
  const inheritLabel = useInheritLabel();
  // The scope's own value when it names one, else the effective value the core
  // read (a legacy settings file without the key means Claude Code; a clean
  // install means the built-in agent). Never the webview's own default here.
  const own = scopeSettings[SettingKey.HARNESS];
  const harness = own ?? settings[SettingKey.HARNESS] ?? DEFAULT_SETTINGS[SettingKey.HARNESS];
  const inherits = scope === 'project' && own === undefined;
  const { offered, statuses } = useOfferedAgents([own, settings[SettingKey.HARNESS], harness]);
  const missing = (id: string) => statuses?.some((status) => status.harness === id && !status.installed) === true;
  const nameOf = (id: HarnessId) => (missing(id) ? t('cli.harness.notInstalledOption', { agent: HARNESS_LABELS[id] }) : HARNESS_LABELS[id]);
  const options: SelectOption[] = [
    ...(scope === 'project'
      ? [{ value: 'inherit', label: inheritLabel(inherits, isHarnessId(harness) ? nameOf(harness) : harness) }]
      : []),
    ...offered.map((id) => ({ value: id, label: nameOf(id) })),
  ];

  return (
    <SettingRow
      label={t('cli.harness.defaultAgent')}
      description={isAcpHarness(harness)
        ? t('cli.harness.externalNote', { harness: HARNESS_LABELS[harness] })
        : harness === 'native' ? t('native.harnessDescription') : t('cli.harness.description')}
      isOverridden={isOverridden(SettingKey.HARNESS)}
    >
      <Select
        value={inherits ? 'inherit' : harness}
        options={options}
        ariaLabel={t('cli.harness.defaultAgent')}
        onChange={(value) => {
          if (value === 'inherit') void resetToGlobal(SettingKey.HARNESS);
          else if (isHarnessId(value)) void updateSetting(SettingKey.HARNESS, value);
        }}
      />
    </SettingRow>
  );
}
