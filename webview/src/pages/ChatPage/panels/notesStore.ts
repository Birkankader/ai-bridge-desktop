import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type Note, type NoteSource } from '@/shared';

/**
 * "Add to notes" from anywhere in the chat: the selection button over a message, the context menu,
 * the canvas. Those sit in different trees, so they fire a window event and the chat's
 * `NotesKeeper` saves the text in the folder the chat is in.
 */
export const ADD_TO_NOTES_EVENT = 'notes:add';

export interface AddToNotesDetail {
  text: string;
  /** Where the text came from; a message of the chat when absent. */
  source?: Omit<NoteSource, 'sessionId' | 'title'> & { title?: string };
}

export function addToNotes(detail: AddToNotesDetail): void {
  window.dispatchEvent(new CustomEvent<AddToNotesDetail>(ADD_TO_NOTES_EVENT, { detail }));
}

/** The notes of [workingDir], newest first, kept current with every window's changes. */
export function useNotes(workingDir: string | null, enabled = true): { notes: Note[]; error: string; loading: boolean; reload: () => void } {
  const { send, subscribe } = useBridgeContext();
  const [notes, setNotes] = useState<Note[]>([]);
  const [error, setError] = useState('');
  const [loading, setLoading] = useState(false);
  const generation = useRef(0);

  const reload = useCallback(() => {
    if (!workingDir || !enabled) return;
    const asked = ++generation.current;
    setLoading(true);
    send<{ notes?: Note[] }>(MessageType.GET_NOTES, { workingDir })
      .then((answer) => {
        if (asked !== generation.current) return;
        setNotes([...(answer?.notes ?? [])].reverse());
        setError('');
      })
      .catch((reason: unknown) => {
        if (asked === generation.current) setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        if (asked === generation.current) setLoading(false);
      });
  }, [send, workingDir, enabled]);

  useEffect(() => {
    setNotes([]);
    setError('');
    reload();
  }, [reload]);

  useEffect(() => {
    if (!workingDir || !enabled) return undefined;
    return subscribe(MessageType.NOTES_CHANGED, (message) => {
      const changed = (message.payload as { workingDir?: string } | undefined)?.workingDir;
      if (!changed || samePath(changed, workingDir)) reload();
    });
  }, [subscribe, workingDir, enabled, reload]);

  return { notes, error, loading, reload };
}

/** Two spellings of one folder: separators and, as on Windows, case do not matter. */
export function samePath(a: string, b: string): boolean {
  const norm = (path: string) => path.replace(/[\\/]+/g, '/').replace(/\/$/, '').toLowerCase();
  return norm(a) === norm(b);
}

/** A note as the composer shows it: a Markdown quote the user can write under. */
export function noteForComposer(note: Pick<Note, 'text'>): string {
  const lines = note.text.replace(/\s+$/, '').split('\n');
  return lines.map((line) => (line ? `> ${line}` : '>')).join('\n') + '\n\n';
}
