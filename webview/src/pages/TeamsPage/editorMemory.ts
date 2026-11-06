/**
 * What an editor of the Teams area (an agent's, a skill's) keeps between two of its mounts, in this
 * window only and never on disk. Each editor has its own memory, made here.
 *
 * Drafts: an editor left with unsaved changes by a way that does not ask (a chat opened from the
 * rail, the palette) keeps them here, by name, and the next editor of that item offers them back
 * while the file is still the one they were made on. The tab row and Back ask first instead.
 *
 * Handover: a save that moves the editor to another path (a new item's first save, a rename, a
 * copy) hands the saved item and its note to the editor that opens there, so it neither asks the
 * core again nor loses the note.
 */
export interface KeptDraftOf<Form> {
  /** The digest of the file the changes were made on; null for a new item. */
  base: string | null;
  form: Form;
  /** The text mode's text, when the editor was in it. */
  raw: string | null;
}

export interface EditorMemory<Form, Detail extends { name: string }> {
  keepDraft: (key: string, draft: KeptDraftOf<Form>) => void;
  /** The draft kept for [key] when it was made on [base]; it is taken either way. */
  takeDraft: (key: string, base: string | null) => KeptDraftOf<Form> | null;
  dropDraft: (key: string) => void;
  handOver: (detail: Detail, note: string) => void;
  /** Read without taking, so an initializer that runs twice reads the same; `dropHandover` takes it. */
  peekHandover: (name: string | null) => { detail: Detail; note: string } | null;
  dropHandover: (name: string | null) => void;
}

const resets: Array<() => void> = [];

export function createEditorMemory<Form, Detail extends { name: string }>(): EditorMemory<Form, Detail> {
  const drafts = new Map<string, KeptDraftOf<Form>>();
  const handovers = new Map<string, { detail: Detail; note: string }>();
  resets.push(() => {
    drafts.clear();
    handovers.clear();
  });
  return {
    keepDraft: (key, draft) => { drafts.set(key, draft); },
    takeDraft: (key, base) => {
      const draft = drafts.get(key);
      drafts.delete(key);
      return draft && draft.base === base ? draft : null;
    },
    dropDraft: (key) => { drafts.delete(key); },
    handOver: (detail, note) => { handovers.set(detail.name, { detail, note }); },
    peekHandover: (name) => (name === null ? null : handovers.get(name) ?? null),
    dropHandover: (name) => { if (name !== null) handovers.delete(name); },
  };
}

/** For tests: every editor forgets everything. */
export function resetEditorMemories(): void {
  for (const reset of resets) reset();
}
