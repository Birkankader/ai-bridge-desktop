import { useCallback } from 'react';
import { setPendingTeam } from '@/pages/ChatPage/ChatInput/composerEvents';
import { useNewBuiltInChat, type NewChatBlock } from './useNewBuiltInChat';

/** Why a chat cannot be started with a team from where the window is; null when it can. */
export type TeamStartBlock = NewChatBlock;

/**
 * Starting a chat with a team: a new chat in the window's own environment (the same call as the
 * rail's New chat) that opens with the team picked. Only the built-in agent takes a team, and a
 * window with no project has nowhere to start it (see {@link useNewBuiltInChat}). The pick travels
 * as a pending pick the new chat's composer takes when it mounts, since an event sent now would be
 * gone before that composer exists.
 */
export function useStartTeamChat(): { block: TeamStartBlock; start: (team: { id: string; name: string }) => void } {
  const { block, resetToNewSession } = useNewBuiltInChat();

  const start = useCallback((team: { id: string; name: string }) => {
    if (!resetToNewSession) return;
    setPendingTeam({ id: team.id, name: team.name });
    resetToNewSession();
  }, [resetToNewSession]);

  return { block, start };
}
