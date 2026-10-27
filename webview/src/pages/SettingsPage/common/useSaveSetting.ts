import { useCallback } from 'react';
import { useSettings } from '@/contexts/SettingsContext';
import type { SettingsState } from '@/types/settings';

/**
 * Saves an app setting to the scope on screen and rejects when the save fails,
 * which is what {@link SavedToggle} needs to show an error and offer Retry.
 */
export function useSaveSetting() {
  const { updateSettingWithScope, scope } = useSettings();
  return useCallback(
    <K extends keyof SettingsState>(key: K, value: SettingsState[K]) =>
      updateSettingWithScope(key, value, scope, { throwOnError: true }),
    [updateSettingWithScope, scope],
  );
}
