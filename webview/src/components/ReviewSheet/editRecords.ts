import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import { parseUserDeclined, toolArguments } from '@/shared';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import { nativeEditWritten, nativePatchEditId, nativePatchFiles, nativePatchFileWritten } from '@/pages/ChatPage/changes/sessionChanges';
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

  // Native journal events carry their own call, approval and result; the review sheet reads the
  // durable intent preview, or the approval preview when the call never reached an intent.
  const declined = new Set<string>();
  const patches = new Map<string, unknown[]>();
  for (const message of messages) {
    for (const envelope of message.nativeEvents ?? []) {
      const event = envelope.event;
      // A patch is one call and many files: each file reads as the single edit it would have been.
      if ((event.type === 'permission_requested' || event.type === 'tool_intent') && event.name === 'apply_patch') {
        nativePatchFiles(event.preview).forEach((file, index) => {
          const id = nativePatchEditId(event.toolCallId, index);
          if (!wanted.has(id)) return;
          records.set(id, {
            toolUseId: id,
            tool: typeof file.tool === 'string' ? file.tool : 'edit_file',
            input: { path: file.path },
            status: 'pending',
            written: nativeEditWritten(file),
          });
        });
        patches.set(event.toolCallId, nativePatchFiles(event.preview).map(file => file.path));
        continue;
      }
      if (event.type === 'tool_result' && patches.has(event.toolCallId)) {
        patches.get(event.toolCallId)?.forEach((path, index) => {
          const record = records.get(nativePatchEditId(event.toolCallId, index));
          if (!record) return;
          record.status = declined.has(event.toolCallId)
            ? 'declined'
            : nativePatchFileWritten(event, path) ? 'applied' : 'failed';
        });
        continue;
      }
      if (event.type === 'tool_call' && wanted.has(event.toolCallId)) {
        if (!records.has(event.toolCallId)) {
          records.set(event.toolCallId, {
            toolUseId: event.toolCallId,
            tool: event.name,
            input: toolArguments(event.arguments),
            status: 'pending',
          });
        }
      } else if ((event.type === 'permission_requested' || event.type === 'tool_intent')
        && wanted.has(event.toolCallId)) {
        const written = nativeEditWritten(event.preview) ?? records.get(event.toolCallId)?.written;
        records.set(event.toolCallId, {
          toolUseId: event.toolCallId,
          tool: event.name,
          input: toolArguments(event.arguments),
          status: 'pending',
          written,
        });
      } else if (event.type === 'permission_resolved' && event.approved === false) {
        declined.add(event.toolCallId);
      } else if (event.type === 'tool_result' && wanted.has(event.toolCallId)) {
        const record = records.get(event.toolCallId);
        if (!record) continue;
        record.status = declined.has(event.toolCallId)
          ? 'declined'
          : event.isError === true
            || event.outcome === 'unknown' || event.outcome === 'terminated' || event.outcome === 'not_started'
            ? 'failed'
            : 'applied';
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

    case 'edit_file':
    case 'write_file': {
      const content = str(record.written?.content) ?? str(record.input.content);
      const original = record.written?.originalFile;
      const created = record.written?.type === 'create' || original === null;
      if (content !== undefined && (created || typeof original === 'string')) {
        const diff = diffOfTexts('file', typeof original === 'string' ? original : '', content);
        const cards = buildDiffCards(diff);
        if (cards.length > 0) return { kind: 'cards', cards, numbered: true, newFile: created };
        return { kind: 'unavailable' };
      }
      // Without the intent preview, the call's own old/new strings still describe an edit.
      if (record.tool === 'edit_file') {
        const oldText = str(record.input.old_string);
        const newText = str(record.input.new_string);
        if (oldText !== undefined && newText !== undefined) {
          const cards = cardsFromSnippets(oldText, newText);
          return cards.length > 0 ? { kind: 'cards', cards, numbered: false, newFile: false } : { kind: 'unavailable' };
        }
      }
      return content === undefined
        ? { kind: 'unavailable' }
        : { kind: 'plain', lines: splitLines(content), reason: 'write-unknown-previous' };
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
export const EDIT_TOOLS: readonly string[] = ['Edit', 'MultiEdit', 'Write', 'NotebookEdit', 'edit_file', 'write_file'];

/** The full text an edit recorded: what it replaced (null for a created file) and what it wrote. */
function fullTextOf(record: EditRecord): { before: string | null; after: string } | null {
  if (record.status !== 'applied') return null;
  const after = str(record.written?.content);
  if (after === undefined) return null;
  const original = record.written?.originalFile;
  const before = typeof original === 'string'
    ? original
    : original === null || record.written?.type === 'create'
      ? null
      : undefined;
  if (before === undefined) return null;
  return { before, after };
}

/**
 * What the whole file looks like after a run of edits, from the full text each
 * one recorded — or, when that cannot be proved, why not.
 *
 * The net view exists only for a continuous chain of applied edits to one file:
 * every edit applied, every one carrying its complete before and after text, and
 * each edit's before equal to the previous edit's after. A gap (a missing or
 * failed edit, a stopped chain, an edit recorded only as a patch) keeps the
 * per-edit view, because joining fragments would be a guess.
 */
export type EditChain =
  | { kind: 'net'; before: string; after: string; edits: number }
  | { kind: 'unavailable'; reason: 'none' | 'not-applied' | 'incomplete' | 'gap' | 'missing' };

/**
 * The net change, or why it cannot be proved. `expectedToolUseIds` is the file's
 * recorded call list: every id must have a loaded record before a total is drawn,
 * so an older page that was never fetched cannot silently pass as the whole file.
 */
export function aggregateEditChain(
  records: readonly EditRecord[],
  expectedToolUseIds?: readonly string[],
  /** The text a recorded native revert left; `null` means the file is gone. */
  revertedTo?: string | null,
): EditChain {
  if (expectedToolUseIds) {
    const expected = new Set(expectedToolUseIds);
    const found = new Set(records.map((record) => record.toolUseId));
    if (expected.size !== expectedToolUseIds.length
      || records.length !== expectedToolUseIds.length
      || expected.size !== found.size
      || [...expected].some((id) => !found.has(id))) {
      return { kind: 'unavailable', reason: 'missing' };
    }
  }
  // Nothing recorded: the pane's own "not loaded" line carries this.
  if (records.length === 0) return { kind: 'unavailable', reason: 'none' };

  let first: { before: string | null; after: string } | null = null;
  let previousAfter = '';
  for (const record of records) {
    const full = fullTextOf(record);
    if (!full) return { kind: 'unavailable', reason: record.status === 'applied' ? 'incomplete' : 'not-applied' };
    if (!first) {
      first = full;
    } else if (full.before !== previousAfter) {
      return { kind: 'unavailable', reason: 'gap' };
    }
    previousAfter = full.after;
  }
  return { kind: 'net', before: first!.before ?? '', after: revertedTo !== undefined ? revertedTo ?? '' : previousAfter, edits: records.length };
}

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
