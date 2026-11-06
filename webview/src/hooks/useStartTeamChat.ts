import { useCallback } from 'react';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { setPendingTeam } from '@/pages/ChatPage/ChatInput/composerEvents';

/** Why a chat cannot be started with a team from where the window is; null when it can. */
export type TeamStartBlock = 'noProject' | 'notBuiltIn' | null;

/**
 * Starting a chat with a team: a new chat in the window's own environment (the same call as the
 * rail's New chat) that opens with the team picked. A new chat starts on `settings.harness`, and only
 * the built-in agent takes a team, so any other choice, and a window with no project, are refused
 * with a reason the caller shows. The pick travels as a pending pick the new chat's composer takes
 * when it mounts, since an event sent now would be gone before that composer exists.
 */
export function useStartTeamChat(): { block: TeamStartBlock; start: (team: { id: string; name: string }) => void } {
  const session = useSessionContextOrNull();
  const settings = useSettingsOrNull();
  const resetToNewSession = session?.resetToNewSession;
  let block: TeamStartBlock = null;
  if (!session?.workingDirectory) block = 'noProject';
  else if (settings && settings.settings.harness !== 'native') block = 'notBuiltIn';

  const start = useCallback((team: { id: string; name: string }) => {
    if (!resetToNewSession) return;
    setPendingTeam({ id: team.id, name: team.name });
    resetToNewSession();
  }, [resetToNewSession]);

  return { block, start };
}
