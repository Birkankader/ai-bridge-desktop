import type { ReactNode } from 'react';
import { useTranslation } from '@/i18n';
import { EntryFrame } from './EntryFrame';

interface Props {
  children: ReactNode;
}

/**
 * Where a question waiting on the user is drawn: at the end of the conversation
 * stream, as the last entry (board 2A), not above the composer.
 *
 * Placement rule for long streams: the card is the last thing in the scroll
 * area and is `sticky` to its bottom edge. While the reader follows the stream
 * it sits in the flow, directly under Claude's last line. If they have scrolled
 * up to read, it stays pinned at the bottom of the scroll area instead of
 * dropping out of sight, so a turn waiting on an answer can never be left
 * waiting unseen — the property the old footer placement had. A card taller
 * than most of the window scrolls inside itself (70vh) rather than covering the
 * conversation.
 *
 * `data-prompt-dock` is what the page asks to leave focus alone: a click in the
 * card is not a click in the transcript, and must not hand focus to the composer.
 */
export function PromptDock({ children }: Props) {
  const { t } = useTranslation('chat');
  return (
    <div data-prompt-dock className="sticky bottom-0 z-10 py-2">
      <EntryFrame label={t('entry.now')} now>
        {/* The padding gives the card's shadow room inside the scroll box. */}
        <div className="-m-3 max-h-[70vh] overflow-y-auto overscroll-contain p-3">{children}</div>
      </EntryFrame>
    </div>
  );
}
