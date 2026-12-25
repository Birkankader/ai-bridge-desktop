import { useEffect, useRef } from 'react';
import { SettingRow } from '../common';
import { useInheritLabel } from '../common/useInheritLabel';
import { Select, type SelectOption } from '@/components/Select';
import { useSettings } from '@/contexts/SettingsContext';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { SettingBadge, SettingBadgeVariant } from '@/components';
import { SettingKey } from '@/types/settings';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useVersionInfo } from '@/hooks/useVersionInfo';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { useFableProbe, shouldProbeFable } from '@/contexts/FableProbeContext';
import type { ModelInfo } from '@/types/slashCommand';
import { DEFAULT_MODEL_ALIAS, withFableFallback } from '@/types/models';
import { useTranslation } from '@/i18n';
import { useIsOverriddenByProject } from '@/utils/settingsScope';

/** One empty list, so the probe effect below does not see a new array on every render. */
const NO_MODELS: ModelInfo[] = [];

/**
 * Claude Code's own `model` default. With another harness running new chats it
 * stays visible but disabled: that harness serves its own catalog, and one of
 * its model ids in Claude's native `model` would break the next Claude chat.
 * For one project the empty choice is the model of all projects, not Claude Code's default.
 */
export function DefaultModelRow() {
  const isOverridden = useIsOverriddenByProject();
  const { t } = useTranslation('settings');
  const { settings } = useSettings();
  const harness = settings[SettingKey.HARNESS] ?? 'claude';
  const externalHarness = harness !== 'claude';
  const { scope, settings: inEffect, scopeSettings: claudeSettings, updateSetting: updateClaudeSetting } = useClaudeSettings();
  const inheritLabel = useInheritLabel();
  const { controlResponse } = useCliConfig();
  const { cliVersion } = useVersionInfo({ enabled: !externalHarness });
  const { probedAvailable, probeFableAvailability } = useFableProbe();
  const { workingDirectory } = useWorkingDir();
  const rawModels = controlResponse?.response?.response?.models ?? NO_MODELS;
  // Same Fable fallback the model picker uses, gated on the per-account probe —
  // so an account that cannot actually select Fable never sees it here either.
  const availableModels = withFableFallback(rawModels, cliVersion, probedAvailable);

  // Settings may be the first place the user looks for the default model, so run
  // the same availability probe the picker does (once per mount; cached backend-side).
  const probeFiredRef = useRef(false);
  useEffect(() => {
    if (externalHarness || !shouldProbeFable(rawModels, cliVersion) || probeFiredRef.current) return;
    probeFiredRef.current = true;
    void probeFableAvailability(workingDirectory ?? undefined);
  }, [externalHarness, rawModels, cliVersion, workingDirectory, probeFableAvailability]);

  const savedModel = claudeSettings.model || '';
  const recommended = t('cli.model.defaultRecommended');
  // Another agent's catalog cannot name a model of Claude Code: its own ID is shown then.
  const nameInEffect = inEffect.model
    ? (externalHarness ? undefined : availableModels.find(({ value }) => value === inEffect.model)?.displayName) ?? inEffect.model
    : recommended;
  const unset = scope === 'project' ? inheritLabel(savedModel === '', nameInEffect) : recommended;
  const modelOptions: SelectOption[] =
    externalHarness
      // The catalog loaded now is the harness's own, so it cannot name Claude's
      // saved model: show what is stored, as the only entry.
      ? [{ value: savedModel, label: savedModel || unset }]
      : availableModels.length === 0
      ? [{ value: '', label: unset }]
      : availableModels.map((m) => ({
          value: m.value === DEFAULT_MODEL_ALIAS ? '' : m.value,
          label: m.value === DEFAULT_MODEL_ALIAS && scope === 'project' ? unset : m.displayName,
        }));

  return (
    <SettingRow
      label={t('cli.model.label')}
      description={externalHarness ? t('cli.model.otherDefaultAgent') : t('cli.model.description')}
      isOverridden={isOverridden('model')}
      badge={
        <SettingBadge
          variant={SettingBadgeVariant.ClaudeNative}
          docHref="https://code.claude.com/docs/en/model-config#setting-your-model"
        />
      }
    >
      <Select
        value={savedModel}
        options={modelOptions}
        disabled={externalHarness}
        ariaLabel={t('cli.model.label')}
        onChange={(value) => void updateClaudeSetting('model', value || null)}
      />
    </SettingRow>
  );
}
