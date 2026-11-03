/**
 * Where a chat's unsent text and attachments are kept. A new chat has no id until its
 * first send, so its draft belongs to the folder it would start in; the same new chat
 * in another folder is another draft.
 */
export function draftKeyOf(sessionId: string | null | undefined, workingDirectory: string | null | undefined): string {
  return sessionId ? `aibridge:draft:${sessionId}` : `aibridge:draft:new:${workingDirectory ?? ''}`;
}

export function readDraft(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    // localStorage may be unavailable in some environments (e.g., tests)
    return null;
  }
}

/** Empty text removes the draft. */
export function writeDraft(key: string, text: string): void {
  try {
    if (text) localStorage.setItem(key, text);
    else localStorage.removeItem(key);
  } catch {
    // Quota or privacy mode: the text stays in the composer for this visit.
  }
}
