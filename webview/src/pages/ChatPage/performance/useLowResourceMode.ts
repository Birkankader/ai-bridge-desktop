import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { SettingKey } from '@/types/settings';

export function useLowResourceMode(): boolean {
  return useSettingsOrNull()?.settings[SettingKey.LOW_RESOURCE_MODE] !== false;
}
