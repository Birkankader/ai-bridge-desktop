import { useCallback } from 'react';
import { markGettingStarted } from '@/components/GettingStarted/gettingStartedStore';
import { setPendingTeam } from '@/pages/ChatPage/ChatInput/composerEvents';
import { useNewBuiltInChat, type NewChatBlock } from './useNewBuiltInChat';

/** Why a chat cannot be started with a team from where the window is; null when it can. */
export type TeamStartBlock = NewChatBlock;

/**
 * Starting a chat with a team: a new chat in the window's own environment (the same call as the
 * rail's New chat) that opens with the team picked. Only the built-in agent takes a team. The pick travels
 * as a pending pick the new chat's composer takes when it mounts, since an event sent now would be
 * gone before that composer exists.
 */
export function useStartTeamChat(): { block: TeamStartBlock; start: (team: { id: string; name: string }) => void } {
  const { block, startWith } = useNewBuiltInChat();

  const start = useCallback((team: { id: string; name: string }) => {
    startWith(() => {
      setPendingTeam({ id: team.id, name: team.name });
      // A chat started with a team is a team picked, for the getting-started list.
      markGettingStarted('team');
    });
  }, [startWith]);

  return { block, start };
}
