import type { SettingEntry } from './catalog';
import { useClaudeSettingsOrNull } from '@/contexts/ClaudeSettingsContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';

type ScopedEntry = Pick<SettingEntry, 'scoped' | 'externalPerProject' | 'settingKey'>;

/**
 * Whether "This project" shows this setting: it can hold a value of its own for it that anything
 * reads, or it holds one already, which "All projects" cannot take away.
 * `harness` is the agent the project's new chats use (the merged value), `held` the keys its files name.
 */
export function isPerProject(entry: ScopedEntry, harness: string | undefined, held: readonly string[] = []): boolean {
  if (!entry.scoped) return false;
  if (!entry.externalPerProject || (harness ?? DEFAULT_SETTINGS[SettingKey.HARNESS]) !== 'native') return true;
  return entry.settingKey !== undefined && held.includes(entry.settingKey);
}

/** {@link isPerProject} for the open project as its settings stand now. */
export function useIsPerProject(): (entry: ScopedEntry) => boolean {
  const app = useSettingsOrNull();
  const claude = useClaudeSettingsOrNull();
  const held = [...(app?.overrides ?? []), ...(claude?.overrides ?? [])];
  return (entry) => isPerProject(entry, app?.settings[SettingKey.HARNESS], held);
}
