import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';

/** Why a new built-in chat cannot be started from where the window is; null when it can. */
export type NewChatBlock = 'noProject' | 'notBuiltIn' | null;

/**
 * A new chat in the window's own environment (the same call as the rail's New chat), for a page
 * that hands that chat's composer something to start with (a team, a skill's `/` command). A new
 * chat starts on `settings.harness`, and only the built-in agent takes what these pages hand over,
 * so any other choice, and a window with no project, are refused with a reason the caller shows.
 */
export function useNewBuiltInChat(): { block: NewChatBlock; resetToNewSession: (() => void) | undefined } {
  const session = useSessionContextOrNull();
  const settings = useSettingsOrNull();
  let block: NewChatBlock = null;
  if (!session?.workingDirectory) block = 'noProject';
  else if (settings && settings.settings.harness !== 'native') block = 'notBuiltIn';
  return { block, resetToNewSession: session?.resetToNewSession };
}
