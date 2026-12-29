import { useEffect } from 'react';
import type { OpenChat } from '@/components/AppShell/openChats';
import { prefetchTranscript, transcriptOf } from '@/hooks/chatStream/transcripts';
import { useLowResourceMode } from '../performance/useLowResourceMode';

/** The first one waits for the chat on screen to be there; the next ones leave room for the user. */
const FIRST_MS = 1200;
const NEXT_MS = 250;
/** The tabs read ahead: the ones on screen most recently. */
const MAX_AHEAD = 8;

/**
 * Reads the chats of the other tabs while the window is quiet, so a tab opens with its messages the
 * first time too, and one whose turn ended meanwhile opens with its answer. In low resource mode a chat
 * is read only when the pointer rests on its tab.
 */
export function useTabsReadAhead(tabs: readonly OpenChat[], currentSessionId: string | null): void {
  const lowResource = useLowResourceMode();
  useEffect(() => {
    if (lowResource) return undefined;
    const due = tabs
      .filter((tab) => {
        const kept = transcriptOf(tab.id);
        return tab.id !== currentSessionId && (!kept || (tab.finishedAt ?? 0) > kept.at);
      })
      .sort((a, b) => b.seenAt - a.seenAt)
      .slice(0, MAX_AHEAD);
    if (due.length === 0) return undefined;
    let timer = 0;
    let live = true;
    const next = async () => {
      const tab = due.shift();
      if (!tab) return;
      await prefetchTranscript(tab.id, tab.workingDir);
      if (live) timer = window.setTimeout(() => void next(), NEXT_MS);
    };
    timer = window.setTimeout(() => void next(), FIRST_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [tabs, currentSessionId, lowResource]);
}
