import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import { parseUserDeclined } from '@/shared';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import {
  buildDiffCards,
  cardsFromSnippets,
  cardsFromStructuredPatch,
  diffOfTexts,
  isStructuredPatch,
  type DiffCard,
} from './diffRows';

/** What became of one edit tool call. */
export type EditStatus = 'pending' | 'applied' | 'declined' | 'failed';

/** One Edit, MultiEdit, Write or NotebookEdit call of the conversation, as the UI has it. */
export interface EditRecord {
  toolUseId: string;
  tool: string;
  input: Record<string, unknown>;
  status: EditStatus;
  /** The CLI's own record of what it wrote (`toolUseResult`), when the result has arrived. */
  written?: Record<string, unknown>;
}

/**
 * The edit calls named by [toolUseIds], found in [messages].
 *
 * Read from what the chat already holds — the assistant's `tool_use` blocks and
 * the user messages carrying their `tool_result` — and nothing else: no request,
 * no file read. A call whose block is not loaded (an older page of a long
 * history that was not fetched) is simply absent from the result.
 */
export function collectEditRecords(
  messages: readonly LoadedMessageDto[],
  toolUseIds: readonly string[],
): Map<string, EditRecord> {
  const wanted = new Set(toolUseIds);
  const records = new Map<string, EditRecord>();

  for (const message of messages) {
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;

    if (message.type === LoadedMessageType.Assistant) {
      for (const block of content) {
        if (block.type !== ContentBlockType.ToolUse) continue;
        const use = block as unknown as { id: string; name: string; input?: Record<string, unknown> };
        if (!wanted.has(use.id)) continue;
        records.set(use.id, { toolUseId: use.id, tool: use.name, input: use.input ?? {}, status: 'pending' });
      }
    } else if (message.type === LoadedMessageType.User) {
      for (const block of content) {
        if (block.type !== ContentBlockType.ToolResult) continue;
        const result = block as unknown as { tool_use_id: string; content?: unknown; is_error?: boolean };
        const record = records.get(result.tool_use_id);
        if (!record) continue;
        record.status = !result.is_error
          ? 'applied'
          : parseUserDeclined(textOf(result.content)) !== null
            ? 'declined'
            : 'failed';
        const written = message.toolUseResult;
        if (written && typeof written === 'object' && !Array.isArray(written)) {
          record.written = written as Record<string, unknown>;
        }
      }
    }
  }

  return records;
}

/** The text of a tool result's content, which is a string or a list of blocks. */
function textOf(content: unknown): string {
  if (typeof content === 'string') return content;
  if (!Array.isArray(content)) return '';
  return content
    .map((block) => (block && typeof block === 'object' && typeof (block as { text?: unknown }).text === 'string' ? (block as { text: string }).text : ''))
    .join('\n');
}

/** What the sheet can honestly show for one edit. */
export type RebuiltEdit =
  /** A diff. `numbered` says whether its line numbers mean positions in the file. */
  | { kind: 'cards'; cards: DiffCard[]; numbered: boolean; newFile: boolean }
  /** Text with no previous version to compare against: drawn plain, never as additions. */
  | { kind: 'plain'; lines: string[]; reason: 'write-unknown-previous' | 'notebook-cell' }
  /** Nothing faithful to draw. */
  | { kind: 'unavailable' };

const str = (value: unknown): string | undefined => (typeof value === 'string' ? value : undefined);

/**
 * Rebuild the diff of one edit from what the conversation recorded.
 *
 * In order of how much the record knows:
 *  1. The CLI's `structuredPatch` in the tool result: the lines it computed
 *     against the file it actually wrote, with real line numbers. It reflects a
 *     partial approval or a reviewer's correction too, which the call's own
 *     input does not (the transcript keeps the model's input as it was).
 *  2. A Write that created the file, or one whose result carries the previous
 *     file: diffed against that.
 *  3. The old and new strings of an Edit or MultiEdit: a diff of the two
 *     snippets, with no line numbers, since where they sit in the file was not
 *     recorded.
 *
 * What it will not do is invent a previous version. A Write with no record of
 * the file it replaced comes back as plain text so the sheet can say so.
 */
export function rebuildEdit(record: EditRecord): RebuiltEdit {
  const written = record.written;

  const patch = written?.structuredPatch;
  if (isStructuredPatch(patch)) {
    const cards = cardsFromStructuredPatch(patch);
    if (cards.length > 0) return { kind: 'cards', cards, numbered: true, newFile: false };
  }

  switch (record.tool) {
    case 'Edit': {
      const oldText = str(record.input.old_string);
      const newText = str(record.input.new_string);
      if (oldText === undefined || newText === undefined) return { kind: 'unavailable' };
      const cards = cardsFromSnippets(oldText, newText);
      return cards.length > 0 ? { kind: 'cards', cards, numbered: false, newFile: false } : { kind: 'unavailable' };
    }

    case 'MultiEdit': {
      const edits = record.input.edits;
      if (!Array.isArray(edits)) return { kind: 'unavailable' };
      const cards: DiffCard[] = [];
      for (const edit of edits) {
        const oldText = str((edit as Record<string, unknown>)?.old_string);
        const newText = str((edit as Record<string, unknown>)?.new_string);
        if (oldText === undefined || newText === undefined) continue;
        cards.push(...cardsFromSnippets(oldText, newText, cards.length));
      }
      return cards.length > 0 ? { kind: 'cards', cards, numbered: false, newFile: false } : { kind: 'unavailable' };
    }

    case 'Write': {
      const content = str(record.input.content);
      if (content === undefined) return { kind: 'unavailable' };
      const original = written?.originalFile;
      const created = written?.type === 'create' || original === null;
      if (created || typeof original === 'string') {
        const diff = diffOfTexts('file', typeof original === 'string' ? original : '', content);
        const cards = buildDiffCards(diff);
        if (cards.length > 0) return { kind: 'cards', cards, numbered: true, newFile: created };
        // Rewritten to the same text: nothing changed, and nothing to draw.
        return { kind: 'unavailable' };
      }
      return { kind: 'plain', lines: splitLines(content), reason: 'write-unknown-previous' };
    }

    case 'NotebookEdit': {
      const source = str(record.input.new_source);
      return source === undefined
        ? { kind: 'unavailable' }
        : { kind: 'plain', lines: splitLines(source), reason: 'notebook-cell' };
    }

    default:
      return { kind: 'unavailable' };
  }
}

function splitLines(text: string): string[] {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  if (lines.length > 1 && lines[lines.length - 1] === '') lines.pop();
  return lines;
}

/** The tool names whose calls the sheet can show. */
export const EDIT_TOOLS: readonly string[] = ['Edit', 'MultiEdit', 'Write', 'NotebookEdit'];

/** Tools that have a stored preview to review while they wait for an answer. */
export const REVIEWABLE_TOOLS: readonly string[] = ['Edit', 'MultiEdit', 'Write'];

/**
 * The calls in [messages] that no result has answered yet, in conversation
 * order: the candidates for "proposals waiting for the user". Whether each one
 * really holds a reviewable change is for the backend to say (a preview exists
 * only for a request that is waiting on a permission answer).
 */
export function unansweredEditCalls(messages: readonly LoadedMessageDto[]): string[] {
  const open: string[] = [];
  const answered = new Set<string>();

  for (const message of messages) {
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type === ContentBlockType.ToolUse && message.type === LoadedMessageType.Assistant) {
        const use = block as unknown as { id: string; name: string };
        if (REVIEWABLE_TOOLS.includes(use.name)) open.push(use.id);
      } else if (block.type === ContentBlockType.ToolResult) {
        answered.add((block as unknown as { tool_use_id: string }).tool_use_id);
      }
    }
  }

  return open.filter((id) => !answered.has(id));
}
