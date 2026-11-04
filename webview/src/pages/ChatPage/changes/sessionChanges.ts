/**
 * The files a conversation has changed so far, worked out from the messages the
 * chat has loaded. It feeds the changes bar above the composer and, through it,
 * the review sheet (components/ReviewSheet).
 *
 * Nothing here asks the backend: a file edit already is a tool call in the
 * transcript, and its result carries the CLI's own `structuredPatch`, so the
 * counts come from data the UI holds. The pure function below is the one place
 * that reads it.
 */
// @ts-expect-error unidiff ships no type declarations
import { diffAsText } from 'unidiff';
import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { ToolResultBlockDto, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType } from '@/dto/common';
import { isContentBlockArray, type LoadedMessageDto } from '@/types';
import { USER_DECLINED_PREFIX, toolArguments, type EngineEventEnvelope } from '@/shared';

export interface SessionFileChange {
  /** The file as the tool named it (absolute when Claude passed an absolute path); a native edit uses the resolved path its intent preview recorded. */
  path: string;
  /** Lines added across every edit of this file in the session. */
  added: number;
  /** Lines removed across every edit of this file in the session. */
  removed: number;
  /** The tool_use ids behind this file, in the order Claude made the calls. */
  toolUseIds: string[];
  /**
   * `pending`: at least one edit is still waiting (no result yet).
   * `applied`: every edit went through. `rejected`: every edit was declined or failed.
   */
  status: 'pending' | 'applied' | 'rejected';
  /**
   * Set after a recorded native revert: the file's text as the revert left it (null means the file
   * is gone). The sheet's net change ends here instead of at the last edit.
   */
  revertedTo?: string | null;
}

export interface ComputeSessionChangesOptions {
  /**
   * True when nothing is running or waiting any more (the turn is over). A tool
   * call that never got a result then never will — the turn was interrupted —
   * so it counts as rejected instead of pending. Left false, every call without
   * a result is pending, which is right while a reply is still streaming.
   */
  settled?: boolean;
}

type EditKind = 'edit' | 'multiedit' | 'write' | 'notebook';

const EDIT_KINDS: Record<string, EditKind> = {
  Edit: 'edit',
  MultiEdit: 'multiedit',
  Write: 'write',
  NotebookEdit: 'notebook',
};

interface PatchLike {
  lines?: unknown;
}

/** Line count of a block of text: a trailing newline ends the last line, it does not start another. */
export function countLines(text: unknown): number {
  if (typeof text !== 'string' || text === '') return 0;
  const lines = text.split('\n').length;
  return text.endsWith('\n') ? lines - 1 : lines;
}

/** `+`/`-` lines of the CLI's own structured patch hunks. */
function countPatchLines(patches: unknown): { added: number; removed: number } | null {
  if (!Array.isArray(patches)) return null;
  let added = 0;
  let removed = 0;
  for (const patch of patches as PatchLike[]) {
    if (!patch || !Array.isArray(patch.lines)) continue;
    for (const line of patch.lines) {
      if (typeof line !== 'string') continue;
      if (line.startsWith('+')) added += 1;
      else if (line.startsWith('-')) removed += 1;
    }
  }
  return { added, removed };
}

/** Lines that differ between two strings, the way the Edit card counts them. */
function diffCounts(before: unknown, after: unknown): { added: number; removed: number } {
  const oldText = typeof before === 'string' ? before : '';
  const newText = typeof after === 'string' ? after : '';
  if (oldText === newText) return { added: 0, removed: 0 };
  // The two strings are fragments of a file, so the last line of each may lack the
  // newline the diff counts as part of the line; give both one so an unchanged last line stays unchanged.
  const ended = (text: string) => (text === '' || text.endsWith('\n') ? text : `${text}\n`);
  try {
    const text = diffAsText(ended(oldText), ended(newText), { context: 0 }) as string;
    // Both fragments may differ only in their final newline; `ended` makes them equal and the
    // diff then holds no change at all, which is 0/0 and not a failed parse.
    if (text === '') return { added: 0, removed: 0 };
    // Count from the hunk headers: a changed source line may itself begin with `++`, `--` or
    // `@@`, so a prefix test cannot tell it apart from a diff header.
    let added = 0;
    let removed = 0;
    let hunks = 0;
    for (const line of text.split('\n')) {
      const header = /^@@ -\d+(?:,(\d+))? \+\d+(?:,(\d+))? @@/.exec(line);
      if (!header) continue;
      hunks += 1;
      removed += header[1] === undefined ? 1 : Number(header[1]);
      added += header[2] === undefined ? 1 : Number(header[2]);
    }
    if (hunks === 0) throw new Error('diff has no hunk header');
    return { added, removed };
  } catch {
    // The text is all the diff can be trusted to say: everything old went, everything new came.
    return { added: countLines(newText), removed: countLines(oldText) };
  }
}

/**
 * Counts already worked out for one durable native journal event. Journal envelopes are
 * immutable and kept by identity while the chat streams, so a WeakMap holds one entry per
 * live event and lets it go with the messages instead of growing an unbounded text map.
 */
const nativeCounts = new WeakMap<object, { added: number; removed: number }>();

function cachedNativeCounts(
  key: object,
  compute: () => { added: number; removed: number },
): { added: number; removed: number } {
  const hit = nativeCounts.get(key);
  if (hit) return hit;
  const counts = compute();
  nativeCounts.set(key, counts);
  return counts;
}

function filePathOf(kind: EditKind, input: Record<string, unknown> | undefined): string {
  if (!input) return '';
  const raw = kind === 'notebook' ? input.notebook_path ?? input.file_path : input.file_path ?? input.path;
  return typeof raw === 'string' ? raw : '';
}

/** One edit's contribution to the totals, preferring what the CLI recorded over what the input implies. */
function countEdit(
  kind: EditKind,
  input: Record<string, unknown> | undefined,
  toolUseResult: unknown,
): { added: number; removed: number } {
  const recorded = countPatchLines(
    toolUseResult && typeof toolUseResult === 'object' ? (toolUseResult as { structuredPatch?: unknown }).structuredPatch : undefined,
  );

  switch (kind) {
    case 'edit':
      // An empty recorded patch is a real answer (the replacement changed nothing).
      return recorded ?? diffCounts(input?.old_string, input?.new_string);
    case 'multiedit': {
      if (recorded) return recorded;
      const edits = Array.isArray(input?.edits) ? (input?.edits as Record<string, unknown>[]) : [];
      let added = 0;
      let removed = 0;
      for (const item of edits) {
        const one = diffCounts(item?.old_string, item?.new_string);
        added += one.added;
        removed += one.removed;
      }
      return { added, removed };
    }
    case 'write': {
      const type = toolUseResult && typeof toolUseResult === 'object'
        ? (toolUseResult as { type?: unknown }).type
        : undefined;
      // Overwriting an existing file: the patch is the change. A new file (or a
      // call whose result is not in yet) is all additions.
      if (type === 'update' && recorded) return recorded;
      return { added: countLines(input?.content), removed: 0 };
    }
    case 'notebook':
      // Only the new cell source is known; what a replaced cell held is not in the call.
      return { added: input?.edit_mode === 'delete' ? 0 : countLines(input?.new_source), removed: 0 };
  }
}

/**
 * Lines added and removed by one file-editing tool call, or null for any other tool.
 * Shared with the step line, which shows the same figures next to the file name.
 */
export function countToolEditLines(
  toolName: string,
  input: Record<string, unknown> | undefined,
  toolUseResult: unknown,
): { added: number; removed: number } | null {
  const kind = EDIT_KINDS[toolName];
  return kind ? countEdit(kind, input, toolUseResult) : null;
}

type Outcome = 'pending' | 'applied' | 'rejected';

function resultBlock(result: LoadedMessageDto | undefined): ToolResultBlockDto | undefined {
  const content = result?.message?.content;
  if (!Array.isArray(content)) return undefined;
  const block = content[0];
  return block && block.type === ContentBlockType.ToolResult ? (block as ToolResultBlockDto) : undefined;
}

function resultText(block: ToolResultBlockDto | undefined): string {
  const value = block?.content;
  if (typeof value === 'string') return value;
  if (Array.isArray(value)) {
    return value.map(part => (part && part.type === ContentBlockType.Text && typeof part.text === 'string' ? part.text : '')).join('');
  }
  return '';
}

function outcomeOf(result: LoadedMessageDto | undefined, settled: boolean): Outcome {
  if (!result) return settled ? 'rejected' : 'pending';
  const block = resultBlock(result);
  if (block?.is_error === true) return 'rejected';
  if (resultText(block).startsWith(USER_DECLINED_PREFIX)) return 'rejected';
  return 'applied';
}

function normalizedKey(path: string): string {
  return path.replace(/\\/g, '/');
}

/** The native intent preview as the Write-shaped record the review sheet already understands. */
export function nativeEditWritten(preview: unknown): Record<string, unknown> | undefined {
  const value = preview && typeof preview === 'object' ? preview as Record<string, unknown> : undefined;
  const after = typeof value?.after === 'string' ? value.after : undefined;
  if (after === undefined) return undefined;
  const before = typeof value?.before === 'string' ? value.before : undefined;
  return {
    type: value?.createsFile === true ? 'create' : 'update',
    originalFile: value?.createsFile === true ? null : before,
    content: after,
  };
}

/** One file of an `apply_patch` preview, in the shape of a single edit's preview. */
export interface NativePatchFile {
  tool?: unknown;
  path?: unknown;
  before?: unknown;
  after?: unknown;
  createsFile?: unknown;
}

/** The files one `apply_patch` card lists, in its order. */
export function nativePatchFiles(preview: unknown): NativePatchFile[] {
  const value = preview && typeof preview === 'object' ? preview as Record<string, unknown> : undefined;
  return value?.tool === 'apply_patch' && Array.isArray(value.files) ? value.files as NativePatchFile[] : [];
}

/** A patch is one call that changes many files; each file is one row, so each needs its own id. */
export function nativePatchEditId(toolCallId: string, index: number): string {
  return `${toolCallId}#${index}`;
}

/** Whether this file of a patch reached the disk: a write that stopped midway names what it wrote. */
export function nativePatchFileWritten(
  result: { isError?: boolean; outcome?: string; content?: unknown },
  path: unknown,
): boolean {
  const content = result.content && typeof result.content === 'object' ? result.content as Record<string, unknown> : undefined;
  if (Array.isArray(content?.written)) return content.written.includes(path);
  return result.isError !== true
    && result.outcome !== 'unknown' && result.outcome !== 'terminated' && result.outcome !== 'not_started';
}

function nativeText(value: unknown): string | undefined {
  return typeof value === 'string' ? value : undefined;
}

/**
 * Every file the loaded messages edit, with the lines added and removed.
 *
 * Reads Edit, Write, MultiEdit and NotebookEdit tool calls and their results.
 * Accepts merged messages (a result sits on its tool_use as `tool_result`, the
 * shape the chat renders) as well as raw ones (the result is a later user entry
 * carrying a `tool_result` block for the same id).
 *
 * - `added` / `removed`: from the result's `structuredPatch` when the CLI
 *   recorded one, else from the call's own input. Edits that were declined or
 *   failed changed nothing, so they add nothing to the totals.
 * - `toolUseIds`: every call that touched the file, in call order, declined ones
 *   included, so a viewer can still show what Claude tried.
 * - `status`: `pending` while any call has no result, else `applied` if any went
 *   through, else `rejected`.
 *
 * Files come back in the order Claude first touched them.
 */
interface ChangeEntry {
  change: SessionFileChange;
  outcomes: Outcome[];
  /** First applied text state before the agent touched the file ('' for a created file). */
  baseline?: string;
  /** Latest text state after an applied edit or a revert. */
  latestAfter?: string;
  /** A native revert touched this file; its counts are recomputed from baseline to latestAfter. */
  reverted?: boolean;
  /** A full revert left no difference; the entry is not part of the conversation's changes. */
  empty?: boolean;
}

export function computeSessionChanges(
  messages: readonly LoadedMessageDto[],
  options: ComputeSessionChangesOptions = {},
): SessionFileChange[] {
  const settled = options.settled === true;

  // Raw transcripts keep results on later user entries; index them by tool_use id.
  const rawResults = new Map<string, LoadedMessageDto>();
  for (const message of messages) {
    if (message.type !== LoadedMessageType.User) continue;
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type === ContentBlockType.ToolResult) {
        rawResults.set((block as ToolResultBlockDto).tool_use_id, message);
      }
    }
  }

  const byPath = new Map<string, ChangeEntry>();

  for (const message of messages) {
    if (message.type !== LoadedMessageType.Assistant) continue;
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;

    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const toolUse = block as ToolUseBlockDto;
      const kind = EDIT_KINDS[toolUse.name];
      if (!kind) continue;
      const path = filePathOf(kind, toolUse.input);
      if (!path) continue;

      const result = toolUse.tool_result ?? rawResults.get(toolUse.id);
      const outcome = outcomeOf(result, settled);

      const key = normalizedKey(path);
      let entry = byPath.get(key);
      if (!entry) {
        entry = { change: { path, added: 0, removed: 0, toolUseIds: [], status: 'rejected' }, outcomes: [] };
        byPath.set(key, entry);
      }
      if (!entry.change.toolUseIds.includes(toolUse.id)) {
        entry.change.toolUseIds.push(toolUse.id);
        entry.outcomes.push(outcome);
        if (outcome !== 'rejected') {
          const counts = countEdit(kind, toolUse.input, result?.toolUseResult);
          entry.change.added += counts.added;
          entry.change.removed += counts.removed;
        }
      }
    }
  }

  // Native edits live in the journal row as app-owned events, not Claude tool_use blocks.
  // Only a recorded result is shown: a permission that is still waiting has no durable
  // proposal the review sheet can page through.
  const nativeEvents = messages.flatMap((message) => message.nativeEvents ?? []);
  const intents = new Map<string, Extract<EngineEventEnvelope['event'], { type: 'tool_intent' }>>();
  const permissions = new Map<string, Extract<EngineEventEnvelope['event'], { type: 'permission_requested' }>>();
  const results = new Map<string, Extract<EngineEventEnvelope['event'], { type: 'tool_result' }>>();
  for (const envelope of nativeEvents) {
    if (envelope.event.type === 'tool_intent') intents.set(envelope.event.toolCallId, envelope.event);
    else if (envelope.event.type === 'permission_requested') permissions.set(envelope.event.toolCallId, envelope.event);
    else if (envelope.event.type === 'tool_result') results.set(envelope.event.toolCallId, envelope.event);
  }
  for (const envelope of nativeEvents) {
    const event = envelope.event;
    if (event.type === 'native_apply' && event.kind === 'file_revert') {
      for (const file of event.files) {
        const entry = byPath.get(normalizedKey(file.path));
        if (!entry) continue;
        entry.reverted = true;
        entry.latestAfter = file.afterText ?? '';
      }
      continue;
    }
    if (event.type === 'tool_call' && event.name === 'apply_patch') {
      const result = results.get(event.toolCallId);
      if (!result) continue;
      const preview = intents.get(event.toolCallId)?.preview ?? permissions.get(event.toolCallId)?.preview;
      nativePatchFiles(preview).forEach((file, index) => {
        const path = nativeText(file.path);
        if (!path) return;
        const key = normalizedKey(path);
        let entry = byPath.get(key);
        if (!entry) {
          entry = { change: { path, added: 0, removed: 0, toolUseIds: [], status: 'rejected' }, outcomes: [] };
          byPath.set(key, entry);
        }
        const id = nativePatchEditId(event.toolCallId, index);
        if (entry.change.toolUseIds.includes(id)) return;
        entry.change.toolUseIds.push(id);
        const written = nativePatchFileWritten(result, path);
        entry.outcomes.push(written ? 'applied' : 'rejected');
        if (!written) return;
        const before = nativeText(file.before);
        const after = nativeText(file.after);
        if (entry.baseline === undefined) entry.baseline = before ?? '';
        if (after !== undefined) entry.latestAfter = after;
        const counts = cachedNativeCounts(file, () => diffCounts(before, after));
        entry.change.added += counts.added;
        entry.change.removed += counts.removed;
      });
      continue;
    }
    if (event.type !== 'tool_call' || (event.name !== 'edit_file' && event.name !== 'write_file')) continue;
    const result = results.get(event.toolCallId);
    if (!result) continue;
    const intent = intents.get(event.toolCallId);
    // The backend resolves and validates the path before it records the intent or, for a call
    // that was declined or failed before intent, the approval preview. Either is the one
    // identity for a file; the call's own argument is the fallback for an older journal row.
    const preview = intent?.preview ?? permissions.get(event.toolCallId)?.preview;
    const previewValue = preview && typeof preview === 'object' ? preview as Record<string, unknown> : undefined;
    const args = toolArguments(event.arguments);
    const path = nativeText(previewValue?.path) ?? nativeText(args.path);
    if (!path) continue;
    const before = nativeText(previewValue?.before);
    const after = nativeText(previewValue?.after);
    const outcome: Outcome = result.isError === true
      || result.outcome === 'unknown' || result.outcome === 'terminated' || result.outcome === 'not_started'
      ? 'rejected'
      : 'applied';

    const key = normalizedKey(path);
    let entry = byPath.get(key);
    if (!entry) {
      entry = { change: { path, added: 0, removed: 0, toolUseIds: [], status: 'rejected' }, outcomes: [] };
      byPath.set(key, entry);
    }
    if (entry.change.toolUseIds.includes(event.toolCallId)) continue;
    entry.change.toolUseIds.push(event.toolCallId);
    entry.outcomes.push(outcome);
    if (outcome === 'rejected') continue;
    if (entry.baseline === undefined) entry.baseline = before ?? '';
    const latest = after ?? (event.name === 'write_file' ? nativeText(args.content) : undefined);
    if (latest !== undefined) entry.latestAfter = latest;
    const counts = cachedNativeCounts(intent ?? event, () => (
      after !== undefined
        ? diffCounts(before, after)
        : event.name === 'write_file'
          ? { added: countLines(args.content), removed: 0 }
          : diffCounts(args.old_string, args.new_string)
    ));
    entry.change.added += counts.added;
    entry.change.removed += counts.removed;
  }

  // A revert replaces the net of that file: count from the first recorded before to the text the
  // revert left, and drop the file when nothing is left. A later edit has already updated
  // `latestAfter`, so an edit after a revert keeps the difference it really leaves.
  for (const entry of byPath.values()) {
    if (!entry.reverted) continue;
    const counts = diffCounts(entry.baseline ?? '', entry.latestAfter ?? '');
    entry.change.added = counts.added;
    entry.change.removed = counts.removed;
    entry.change.revertedTo = entry.latestAfter ?? '';
    entry.empty = counts.added === 0 && counts.removed === 0;
  }

  return [...byPath.values()]
    .filter((entry) => !entry.empty)
    .map(({ change, outcomes }) => ({
      ...change,
      status: outcomes.includes('pending') ? 'pending' : outcomes.includes('applied') ? 'applied' : 'rejected',
    }));
}

/**
 * Whether the loaded messages ran a command: its effects are not in {@link computeSessionChanges},
 * which is why the bar then asks git what the working tree says.
 */
export function hasCommandCalls(messages: readonly LoadedMessageDto[]): boolean {
  for (const message of messages) {
    for (const envelope of message.nativeEvents ?? []) {
      const { event } = envelope;
      if (event.type === 'tool_call' && (event.name === 'run_command' || event.name === 'start_process')) return true;
    }
    if (message.type !== LoadedMessageType.Assistant) continue;
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const name = (block as ToolUseBlockDto).name;
      if (name === 'Bash' || name === 'PowerShell') return true;
    }
  }
  return false;
}

/** Totals for the bar: files that changed (or are about to), and their lines. */
export function summarizeSessionChanges(changes: readonly SessionFileChange[]): {
  files: number;
  added: number;
  removed: number;
  pending: number;
} {
  let files = 0;
  let added = 0;
  let removed = 0;
  let pending = 0;
  for (const change of changes) {
    if (change.status === 'rejected') continue;
    files += 1;
    added += change.added;
    removed += change.removed;
    if (change.status === 'pending') pending += 1;
  }
  return { files, added, removed, pending };
}
