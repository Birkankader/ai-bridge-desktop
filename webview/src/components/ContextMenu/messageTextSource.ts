type MessageTextSource = (messageUuid: string) => string | null;

let source: MessageTextSource | null = null;

/**
 * Let the context menu copy a message as it was written (Markdown), not as the
 * rendered page shows it. The transcript owns the messages, and the menu is
 * drawn above every page, so the transcript hands its lookup over here.
 *
 * @returns Undoes the registration, unless a newer one replaced it.
 */
export function provideMessageText(next: MessageTextSource): () => void {
  source = next;
  return () => {
    if (source === next) source = null;
  };
}

export function messageTextFor(messageUuid: string): string | null {
  return source?.(messageUuid) ?? null;
}
