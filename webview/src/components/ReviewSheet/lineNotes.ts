import { useCallback, useMemo, useState } from 'react';
import type { TFunction } from 'i18next';
import { useTranslation } from '@/i18n';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { insertIntoComposer } from '@/pages/ChatPage/ChatInput/composerEvents';
import { projectRelativePath } from '@/pages/ChatPage/message-renderers/stepSummary';

/**
 * A note the reviewer wrote against one line of the change (board 2B: "note to
 * Claude, line 370").
 *
 * Notes are UI state only. Nothing about them exists in the permission protocol:
 * they are composed into the text of "Reject and explain", which already reaches
 * Claude as the reason of a declined tool call (see composeRejection).
 */
export interface LineNote {
  id: string;
  /** Which file the line number counts: the proposal ('new') or the file on disk ('old'). */
  side: 'old' | 'new';
  line: number;
  /** The text of the line when the note was written, so the note still says what it is about if lines move. */
  excerpt: string;
  text: string;
}

/** Where a note is being written, or would be. */
export interface NoteAnchor {
  side: 'old' | 'new';
  line: number;
  excerpt: string;
}

export function noteKey(side: 'old' | 'new', line: number): string {
  return `${side}:${line}`;
}

export interface LineNotes {
  notes: readonly LineNote[];
  /** The line a note is being written for, if any. */
  composer: NoteAnchor | null;
  /** The note already on [anchor], if any. */
  noteAt(side: 'old' | 'new', line: number): LineNote | undefined;
  openComposer(anchor: NoteAnchor): void;
  closeComposer(): void;
  /** Save [text] on the line being written; empty text removes the note instead. */
  saveNote(text: string): void;
  removeNote(id: string): void;
  clear(): void;
  /**
   * A line comment rather than a note kept in the review: saving sends it to the chat composer as
   * context (see {@link useLineComments}). Such a diff can be commented on any line, numbered or not.
   */
  toComposer?: boolean;
}

let nextId = 0;

/** The notes of one review. */
export function useLineNotes(): LineNotes {
  const [notes, setNotes] = useState<readonly LineNote[]>([]);
  const [composer, setComposer] = useState<NoteAnchor | null>(null);

  const noteAt = useCallback(
    (side: 'old' | 'new', line: number) => notes.find((n) => n.side === side && n.line === line),
    [notes],
  );

  const saveNote = useCallback(
    (text: string) => {
      if (!composer) return;
      const trimmed = text.trim();
      setNotes((prev) => {
        const others = prev.filter((n) => !(n.side === composer.side && n.line === composer.line));
        if (!trimmed) return others;
        const existing = prev.find((n) => n.side === composer.side && n.line === composer.line);
        const note: LineNote = {
          id: existing?.id ?? `note-${++nextId}`,
          side: composer.side,
          line: composer.line,
          excerpt: composer.excerpt,
          text: trimmed,
        };
        // File order, so the composed text reads top to bottom.
        return [...others, note].sort((a, b) => (a.side === b.side ? a.line - b.line : a.side === 'old' ? -1 : 1));
      });
      setComposer(null);
    },
    [composer],
  );

  const removeNote = useCallback((id: string) => setNotes((prev) => prev.filter((n) => n.id !== id)), []);
  const clear = useCallback(() => {
    setNotes([]);
    setComposer(null);
  }, []);

  return useMemo(
    () => ({
      notes,
      composer,
      noteAt,
      openComposer: setComposer,
      closeComposer: () => setComposer(null),
      saveNote,
      removeNote,
      clear,
    }),
    [notes, composer, noteAt, saveNote, removeNote, clear],
  );
}

/** Longest excerpt of a line quoted back to Claude. */
const EXCERPT_LIMIT = 100;

function quote(text: string): string {
  const flat = text.trim().replace(/\s+/g, ' ');
  const cut = flat.length > EXCERPT_LIMIT ? `${flat.slice(0, EXCERPT_LIMIT)}...` : flat;
  return JSON.stringify(cut);
}

/**
 * A comment on one line, as the chat composer receives it.
 *
 * A snippet whose position was not recorded has no line number and is named by its text alone.
 */
export function composeLineComment(t: TFunction<'review'>, filePath: string, anchor: NoteAnchor, text: string): string {
  const values = { file: filePath, line: anchor.line };
  const where = anchor.line <= 0 ? t('comment.draftFile', values)
    : anchor.side === 'old' ? t('comment.draftRemoved', values) : t('comment.draftLine', values);
  return `${where} (${quote(anchor.excerpt)}): ${text.trim()}`;
}

/**
 * Comments on the lines of a change already made: written under the line, and sent to the chat
 * composer as context. They add to the draft like a quoted selection does and are not kept here, so
 * the draft is the one place they can be changed or dropped before sending.
 */
export function useLineComments(filePath: string, onCommentAdded?: () => void): LineNotes {
  const { t } = useTranslation('review');
  const [composer, setComposer] = useState<NoteAnchor | null>(null);
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;

  return useMemo(
    () => ({
      notes: [],
      composer,
      toComposer: true,
      noteAt: () => undefined,
      openComposer: setComposer,
      closeComposer: () => setComposer(null),
      saveNote: (text: string) => {
        if (composer && text.trim()) {
          insertIntoComposer(composeLineComment(t, projectRelativePath(filePath, workingDirectory), composer, text));
          onCommentAdded?.();
        }
        setComposer(null);
      },
      removeNote: () => undefined,
      clear: () => setComposer(null),
    }),
    [composer, filePath, workingDirectory, onCommentAdded, t],
  );
}

/**
 * The text Claude receives when the reviewer rejects with an explanation.
 *
 * Written in English whatever the interface language is, like the other notices
 * Claude is sent (the edited-proposal reminder): it is read by the model, not by
 * the user. The explanation comes first, then each line note with the line it is
 * about, so a note makes sense on its own.
 *
 * Empty when there is nothing to say, which makes the rejection a plain one.
 */
export function composeRejection(explanation: string, notes: readonly LineNote[], fileName: string): string {
  const parts: string[] = [];
  const text = explanation.trim();
  if (text) parts.push(text);

  if (notes.length > 0) {
    const lines = notes.map((note) => {
      const where =
        note.side === 'new'
          ? `line ${note.line} of the proposed ${fileName}`
          : `line ${note.line} of the current ${fileName} (removed by the proposal)`;
      return `- ${where} (${quote(note.excerpt)}): ${note.text.trim()}`;
    });
    parts.push(`Notes on specific lines of the rejected change:\n${lines.join('\n')}`);
  }

  return parts.join('\n\n');
}
