import { useCallback } from 'react';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useCurrentModel } from '@/hooks/useCurrentModel';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { SettingKey, type ReasoningEffort } from '@/types/settings';
import { EFFORT_AUTO, type EffortLevelDef, ULTRACODE_EFFORT, getEffortDef, getModelEffortConfig, isUltracodeAvailable, nextEffortStep, parseEffortLevel } from '@/types/effort';
import { beginEffortSave, finishEffortSave, useEffortSaveState } from './effortSaveState';

export interface UseEffortReturn {
  supportsEffort: boolean;
  levels: string[];
  current: string;
  def: EffortLevelDef;
  ultracodeAvailable: boolean;
  ultracodeEnabled: boolean;
  isSaving: boolean;
  error: string | null;
  cycle: () => void;
  setLevel: (key: string) => void;
  enableUltracode: () => void;
}

/** CLI-advertised effort choices, saved privately by AI Bridge for the next message. */
export function useEffort(): UseEffortReturn {
  const claude = useClaudeSettings();
  const app = useSettings();
  const { workingDirectory } = useWorkingDir();
  const { send } = useBridgeContext();
  const { controlResponse } = useCliConfig();
  const currentModel = useCurrentModel();
  const { t } = useTranslation('common');
  const scope = workingDirectory ? 'project' : 'global';
  const saveKey = JSON.stringify([scope, workingDirectory ?? null]);
  const saveState = useEffortSaveState(saveKey);
  const { supportsEffort, levels } = getModelEffortConfig(controlResponse, currentModel);
  const savedEffort = app.settings[SettingKey.REASONING_EFFORT] ?? EFFORT_AUTO;
  const current = parseEffortLevel(savedEffort, levels);
  const ultracodeAvailable = supportsEffort && isUltracodeAvailable(levels, claude.settings.disableWorkflows);
  const ultracodeEnabled = ultracodeAvailable && claude.settings.ultracode === true;
  const def: EffortLevelDef = ultracodeEnabled
    ? { key: 'ultracode', label: t('effortLevels.ultracode'), filledDots: levels.length, totalDots: levels.length }
    : getEffortDef(current, levels);

  const saveChoice = useCallback((key: string, ultracode: boolean) => {
    if (!supportsEffort || (key !== EFFORT_AUTO && !levels.includes(key)) || !beginEffortSave(saveKey)) return;
    void (async () => {
      const rollback: Array<() => Promise<void>> = [];
      const strict = { throwOnError: true };
      const setUltracode = async (value: boolean | null) => {
        await claude.updateSettingWithScope('ultracode', value, scope, strict);
        rollback.push(() => claude.updateSettingWithScope('ultracode', scope === 'project' && !claude.overrides.includes('ultracode') ? null : claude.settings.ultracode ?? null, scope, strict));
      };
      try {
        // A project null would reveal a globally enabled flag; false explicitly
        // turns it off for this project without changing another project's state.
        if (!ultracode && claude.settings.ultracode === true) await setUltracode(scope === 'project' ? false : null);
        await app.updateSettingWithScope(SettingKey.REASONING_EFFORT, key as ReasoningEffort, scope, strict);
        rollback.push(async () => {
          if (scope === 'project' && !app.overrides.includes(SettingKey.REASONING_EFFORT)) {
            const response = await send<{ status?: string; error?: string }>(MessageType.SAVE_SETTINGS, { key: SettingKey.REASONING_EFFORT, value: null, scope, workingDir: workingDirectory });
            if (response?.status === 'error') throw new Error(response.error || 'Save failed');
          } else {
            await app.updateSettingWithScope(SettingKey.REASONING_EFFORT, savedEffort, scope, strict);
          }
        });
        if (ultracode && claude.settings.ultracode !== true) await setUltracode(true);
        finishEffortSave(saveKey, null);
      } catch {
        for (const restore of rollback.reverse()) {
          try { await restore(); } catch { /* Re-read the actual state below. */ }
        }
        await Promise.allSettled([app.refreshSettings(), claude.refreshSettings()]);
        finishEffortSave(saveKey, t('effortControl.saveFailed'));
      }
    })();
  }, [supportsEffort, levels, saveKey, claude, app, scope, send, workingDirectory, savedEffort, t]);

  const enableUltracode = useCallback(() => {
    if (ultracodeAvailable) saveChoice(ULTRACODE_EFFORT, true);
  }, [ultracodeAvailable, saveChoice]);
  const setLevel = useCallback((key: string) => saveChoice(key, false), [saveChoice]);
  const cycle = useCallback(() => {
    if (!supportsEffort) return;
    const step = nextEffortStep(savedEffort, ultracodeEnabled, levels, ultracodeAvailable);
    if (step.kind === 'ultracode') enableUltracode();
    else setLevel(step.key);
  }, [supportsEffort, savedEffort, ultracodeEnabled, levels, ultracodeAvailable, enableUltracode, setLevel]);

  return { supportsEffort, levels, current, def, ultracodeAvailable, ultracodeEnabled, ...saveState, cycle, setLevel, enableUltracode };
}
