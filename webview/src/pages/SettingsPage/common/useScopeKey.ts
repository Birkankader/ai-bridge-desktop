import { useSettings } from '@/contexts/SettingsContext';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';

/**
 * Which scope a row edits: both settings scopes and the project they belong to.
 *
 * A row that keeps a local draft while it saves is keyed by this, so an
 * in-flight save stays with the scope where the edit was made and its draft or
 * feedback never shows up under another scope or project.
 */
export function useScopeKey(): string {
  const { scope } = useSettings();
  const { scope: claudeScope } = useClaudeSettings();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  return JSON.stringify([scope, claudeScope, workingDirectory]);
}
