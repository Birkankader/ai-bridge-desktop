import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import type { PermissionsConfig } from '@/types/claude-settings';

/**
 * One key of Claude's native `permissions` object at the scope on screen.
 *
 * Every write sends the whole object back with only that key changed, so the
 * rules and other keys the user keeps there (allow/deny lists) stay untouched.
 */
export function usePermissionsSetting() {
  const { scopeSettings, updateSetting } = useClaudeSettings();
  const permissions = (scopeSettings.permissions ?? {}) as PermissionsConfig;

  const savePermissionsKey = async (key: keyof PermissionsConfig, value: unknown) => {
    const current = (scopeSettings.permissions ?? {}) as Record<string, unknown>;
    await updateSetting('permissions', { ...current, [key]: value } as PermissionsConfig);
  };

  const deletePermissionsKey = async (key: keyof PermissionsConfig) => {
    const updated = { ...((scopeSettings.permissions ?? {}) as Record<string, unknown>) };
    delete updated[key];
    await updateSetting('permissions', updated as PermissionsConfig);
  };

  return { permissions, savePermissionsKey, deletePermissionsKey };
}
