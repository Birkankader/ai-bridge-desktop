/**
 * Adds text to the end of the composer draft and puts the caret after it.
 *
 * Fired by callers that sit outside the composer's tree — the context menu's
 * "Quote selection" and the palette's quick requests. Appending, never
 * replacing, so whatever the user had already typed survives.
 */
export const INSERT_INTO_COMPOSER_EVENT = 'composer:insert-text';

export interface InsertIntoComposerDetail {
  text: string;
}

export function insertIntoComposer(text: string): void {
  window.dispatchEvent(new CustomEvent<InsertIntoComposerDetail>(INSERT_INTO_COMPOSER_EVENT, { detail: { text } }));
}

/**
 * Replaces the composer draft and puts the caret at its end, instead of appending. Used to complete
 * a picked `/command` to `/<name> ` so the user can type its argument. The composer re-runs its `/`
 * detection afterwards, so the next Enter still goes through the command's expansion rather than
 * sending the literal text.
 */
export const SET_COMPOSER_DRAFT_EVENT = 'composer:set-draft';

export interface SetComposerDraftDetail {
  text: string;
}

export function setComposerDraft(text: string): void {
  window.dispatchEvent(new CustomEvent<SetComposerDraftDetail>(SET_COMPOSER_DRAFT_EVENT, { detail: { text } }));
}

/**
 * A message the user stopped before it was answered, handed back to the composer of its chat: its
 * text goes first in the draft and its attachments (in the form a send carries them) back on the
 * composer, so nothing typed or picked is lost.
 */
export const RESTORE_TO_COMPOSER_EVENT = 'composer:restore-message';

export interface RestoreToComposerDetail {
  sessionId: string;
  text: string;
  attachments: unknown[];
}

export function restoreToComposer(detail: RestoreToComposerDetail): void {
  window.dispatchEvent(new CustomEvent<RestoreToComposerDetail>(RESTORE_TO_COMPOSER_EVENT, { detail }));
}

/** The draft with [text] put before it, separated by a blank line. */
export function putBeforeDraft(draft: string, text: string): string {
  return draft.trim() ? text + '\n\n' + draft.replace(/^\s+/, '') : text;
}

/** The draft with [text] added after it, separated by a blank line. */
export function appendToDraft(draft: string, text: string): string {
  return draft.trim() ? draft + '\n\n' + text : text;
}

/** [text] as a Markdown quote, followed by an empty line to write the reply on. */
export function quoteForReply(text: string): string {
  const lines = text.replace(/\s+$/, '').split('\n');
  return lines.map(line => (line ? '> ' + line : '>')).join('\n') + '\n\n';
}

/** A team picked outside the chat (the Teams page, the palette) for the composer of the chat about to open. */
export interface PendingTeam {
  id: string;
  name: string;
}

/** Long enough for a new chat to mount, short enough that a pick never lands on a later chat. */
export const PENDING_TEAM_TTL_MS = 15_000;

let pendingTeam: { team: PendingTeam; at: number } | null = null;

/** Fired on the window when a pick is stored, so a new-chat composer that is already mounted takes it at once. */
export const PENDING_TEAM_EVENT = 'composer:pending-team';

/**
 * Remembers the team the next built-in chat starts with. A window event fired before the new chat
 * mounts its composer would be lost, so the pick waits here until the composer takes it.
 */
export function setPendingTeam(team: PendingTeam): void {
  pendingTeam = { team, at: Date.now() };
  window.dispatchEvent(new CustomEvent(PENDING_TEAM_EVENT));
}

/** Reads and clears the pending pick; once, and only while it is fresh. */
export function takePendingTeam(): PendingTeam | null {
  const held = pendingTeam;
  pendingTeam = null;
  return held && Date.now() - held.at <= PENDING_TEAM_TTL_MS ? held.team : null;
}

/** Forgets a pending pick without applying it. */
export function clearPendingTeam(): void {
  pendingTeam = null;
}

/**
 * Text picked outside the chat for the composer of the new built-in chat about to open: Try it on a
 * skill puts `/<name> ` there. It waits like a pending team, and is taken the same way, once and
 * only while fresh; nothing is sent.
 */
let pendingText: { text: string; at: number; anyAgent: boolean } | null = null;

/** Fired on the window when text is stored, so a new-chat composer that is already mounted takes it at once. */
export const PENDING_COMPOSER_TEXT_EVENT = 'composer:pending-text';

/**
 * [anyAgent]: the text is plain words (the first message of a chat started from a Jira issue), so
 * the new chat takes it whichever agent runs it. Without it the text is a built-in `/command`.
 */
export function setPendingComposerText(text: string, anyAgent = false): void {
  pendingText = { text, at: Date.now(), anyAgent };
  window.dispatchEvent(new CustomEvent(PENDING_COMPOSER_TEXT_EVENT));
}

/** Reads and clears the pending text; once, and only while it is fresh. */
export function takePendingComposerText(): string | null {
  const held = pendingText;
  pendingText = null;
  return held && Date.now() - held.at <= PENDING_TEAM_TTL_MS ? held.text : null;
}

/** Whether the waiting text is for a new chat of any agent, not only the built-in one. */
export function pendingComposerTextIsForAnyAgent(): boolean {
  return pendingText?.anyAgent === true;
}

/** Forgets pending text without applying it. */
export function clearPendingComposerText(): void {
  pendingText = null;
}

/**
 * The first message of a chat about to open in one folder, sent as soon as that chat's composer is
 * ready, through the same send as anything typed: a chat started from a Jira issue. Its pictures and
 * files are plain data; the composer turns them into its own attachments and leaves out what its
 * agent does not take. Taken once, only while fresh, and only by a new chat in that folder.
 */
export interface PendingFirstMessage {
  workingDir: string;
  text: string;
  images: Array<{ fileName: string; mimeType: string; base64: string; size: number }>;
  files: Array<{ fileName: string; absolutePath: string; size?: number }>;
}

let pendingFirst: { message: PendingFirstMessage; at: number } | null = null;

/**
 * Longer than a picked team waits: the new chat also waits to know whether its model takes
 * pictures, and this message is only for a new chat in its own folder, so it cannot land elsewhere.
 */
export const PENDING_FIRST_MESSAGE_TTL_MS = 60_000;

/** A folder as one spelling: either slash, no slash at the end, any case (Windows paths are not case-sensitive). */
function folderKey(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();
}

/** Fired on the window when a first message is stored, so a new-chat composer already on screen sends it. */
export const PENDING_FIRST_MESSAGE_EVENT = 'composer:pending-first-message';

export function setPendingFirstMessage(message: PendingFirstMessage): void {
  pendingFirst = { message, at: Date.now() };
  window.dispatchEvent(new CustomEvent(PENDING_FIRST_MESSAGE_EVENT));
}

/**
 * Reads and clears the waiting first message when it is for a new chat in [workingDir] and still
 * fresh. One for another folder stays, to lapse.
 */
export function takePendingFirstMessage(workingDir: string | null | undefined): PendingFirstMessage | null {
  const held = pendingFirst;
  if (!held || !workingDir || folderKey(held.message.workingDir) !== folderKey(workingDir)) return null;
  pendingFirst = null;
  return Date.now() - held.at <= PENDING_FIRST_MESSAGE_TTL_MS ? held.message : null;
}

/** Forgets a waiting first message without sending it. */
export function clearPendingFirstMessage(): void {
  pendingFirst = null;
}

/**
 * The draft with [text] (a `/command `) put first, so the command is what the composer reads; what
 * the draft held stays after it, as the command's words.
 */
export function prependToDraft(draft: string, text: string): string {
  return draft.trim() ? text + draft.replace(/^\s+/, '') : text;
}
