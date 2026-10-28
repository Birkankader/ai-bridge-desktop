import { useEffect, useState } from 'react';

/**
 * The strip at the bottom of the chat — the activity line, the changes bar and
 * the composer. (A question waiting on the user — approval, plan, AskUserQuestion
 * — is not here: it is the last entry of the stream, see PromptDock.)
 *
 * Named because a collapsed review has to sit above it and cannot see it from
 * where it is drawn: the review lives in a portal, so there is no layout
 * relationship to lean on and no shared parent to ask.
 */
export const CHAT_FOOTER_ID = 'chat-footer';

/**
 * How tall that strip is right now, in pixels, or 0 when there is none.
 *
 * Measured rather than assumed because it is not one height: the composer grows
 * with the draft and its attachments, and the changes bar and the activity line
 * come and go.
 */
export function useChatFooterHeight(): number {
  const [height, setHeight] = useState(0);

  useEffect(() => {
    const footer = document.getElementById(CHAT_FOOTER_ID);
    if (!footer) {
      setHeight(0);
      return;
    }

    // Follows the element rather than sampling it once: the panel that occupies
    // this strip changes as the turn goes on, and a stale height would leave the
    // review either overlapping it or floating above nothing.
    const observer = new ResizeObserver(() => {
      setHeight(footer.getBoundingClientRect().height);
    });
    observer.observe(footer);
    setHeight(footer.getBoundingClientRect().height);

    return () => observer.disconnect();
  }, []);

  return height;
}
