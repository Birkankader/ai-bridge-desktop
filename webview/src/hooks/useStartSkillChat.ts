import { useCallback } from 'react';
import { setPendingComposerText } from '@/pages/ChatPage/ChatInput/composerEvents';
import { useNewBuiltInChat, type NewChatBlock } from './useNewBuiltInChat';

/**
 * Try it on a skill: a new built-in chat in the window's own environment with `/<name> ` in its
 * composer and nothing sent, so the user types the words and sends. Refused for the same reasons as
 * starting a chat with a team (see {@link useNewBuiltInChat}). The text waits as pending composer
 * text the new chat's composer takes when it mounts.
 */
export function useStartSkillChat(): { block: NewChatBlock; start: (skill: string) => void } {
  const { block, resetToNewSession } = useNewBuiltInChat();

  const start = useCallback((skill: string) => {
    if (!resetToNewSession) return;
    setPendingComposerText(`/${skill} `);
    resetToNewSession();
  }, [resetToNewSession]);

  return { block, start };
}
