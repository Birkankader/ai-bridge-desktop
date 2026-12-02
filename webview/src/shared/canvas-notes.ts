/**
 * The canvas of a built-in chat and the user's notes of a folder, as the core keeps them
 * (`native/canvas.rs` and `notes/mod.rs`) and answers them (`GET_CANVAS`, `GET_NOTES`).
 */

/** How a canvas document is shown: Markdown read as text, code with its language, or an HTML page. */
export type CanvasKind = 'markdown' | 'code' | 'html';

/** An earlier version of a canvas document, named only: its text stays on disk until restored. */
export interface CanvasVersion {
  version: number;
  title?: string;
  kind?: CanvasKind;
  language?: string;
  updatedAt?: string;
  updatedBy?: 'agent' | 'user';
  bytes: number;
}

/** One canvas document, as `canvas.json` keeps it, with `history` naming the earlier versions. */
export interface CanvasDocument {
  id: string;
  title: string;
  kind: CanvasKind;
  language?: string;
  content: string;
  version: number;
  createdAt?: string;
  updatedAt?: string;
  updatedBy?: 'agent' | 'user';
  /** The version the agent last read or wrote; behind `version` while the user's edit is unread. */
  seenVersion?: number;
  history: CanvasVersion[];
}

/** Where a note came from. */
export interface NoteSource {
  kind: 'chat' | 'canvas' | 'user' | 'agent';
  sessionId?: string;
  title?: string;
}

/** One note of a folder. */
export interface Note {
  id: string;
  text: string;
  createdAt: string;
  updatedAt: string;
  source?: NoteSource;
}
