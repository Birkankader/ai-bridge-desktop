import { useSettings } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';

/**
 * Whether the review opens by itself when a permission prompt goes up.
 *
 * Off, the prompt stands alone and the review waits to be asked for by clicking
 * the file name in it. That click is a different path and is never gated by
 * this — the change is stored either way, so there is always something to show.
 *
 * Read from the merged settings, never from the scope the settings screen
 * happens to be showing: the question is what applies to this chat (#349).
 */
export function useAutoOpenDiffEnabled(): boolean {
  const { settings } = useSettings();
  // Absent reads as on, which is the behaviour that shipped.
  return settings[SettingKey.AUTO_OPEN_DIFF_ON_PERMISSION] !== false;
}
