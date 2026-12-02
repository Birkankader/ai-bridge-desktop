import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isContentBlockArray, type LoadedMessageDto, type NativeToolProjection } from '@/types';
import { isStepTool } from './message-renderers/stepSummary';
import { canvasCardFacts } from './message-renderers/canvasCard';
import { toolStatus } from './message-renderers/ToolRenderers/common/toolStatus';

export type BodyItem =
  | { kind: 'message'; message: LoadedMessageDto }
  /** A run of consecutive messages that are nothing but tool steps, drawn as one card. */
  | { kind: 'steps'; messages: LoadedMessageDto[]; stepCount: number; summary: StepRunSummary };

/**
 * What the run is actually doing, from its recorded results:
 * `running` while a call has no result and the reply is still streaming,
 * `unavailable` when a call ended without a result, and the outcome states
 * otherwise. `completed` says only that every call has a successful result;
 * it never infers that the task itself succeeded.
 */
export type StepRunStatus = 'running' | 'failed' | 'declined' | 'unavailable' | 'completed';

/** What a run did, counted the way its card says it: "Read 3 files, ran 2 commands". */
export interface StepRunSummary {
  /** Compact operations in the run, the secondary figure beside the title. */
  count: number;
  status: StepRunStatus;
  /** The distinct files read and edited: one file read in thirty pages is one file. */
  read: Set<string>;
  edited: Set<string>;
  searched: number;
  commands: number;
  other: number;
  failed: number;
}

const READ_TOOLS = new Set(['Read', 'NotebookRead', 'read_file']);
const SEARCH_TOOLS = new Set([
  'Grep', 'Glob', 'WebSearch', 'WebFetch', 'ToolSearch', 'search_files', 'list_files', 'list_symbols', 'git_status', 'git_diff', 'git_log',
  'web_search', 'web_fetch', 'find_definitions', 'find_references', 'map_project', 'search_code',
  'search_chats',
]);
const EDIT_TOOLS = new Set(['Edit', 'MultiEdit', 'Write', 'NotebookEdit', 'edit_file', 'write_file']);
const COMMAND_TOOLS = new Set(['Bash', 'PowerShell', 'run_command', 'start_process']);

/**
 * The native tools that are not part of a step run: `update_plan` is drawn as
 * the plan itself (NativePlanNotice), so its row is hidden while its journal
 * entry stays.
 */
const HIDDEN_NATIVE_TOOLS = new Set(['update_plan']);

const STATUS_RANK: Record<StepRunStatus, number> = {
  completed: 0, unavailable: 1, running: 2, declined: 3, failed: 4,
};

function statusOf(toolResult: LoadedMessageDto | undefined, isStreaming: boolean): StepRunStatus {
  switch (toolStatus(toolResult, isStreaming)) {
    case 'success': return 'completed';
    case 'error': return 'failed';
    case 'declined': return 'declined';
    case 'progress': return 'running';
    case 'pending': return 'unavailable';
  }
}

function emptySummary(): StepRunSummary {
  return { count: 0, status: 'completed', read: new Set(), edited: new Set(), searched: 0, commands: 0, other: 0, failed: 0 };
}

/** The file a call is about, or its own id when it names none, so it still counts once. */
function targetOf(input: unknown, id: string): string {
  const fields = input && typeof input === 'object' ? input as Record<string, unknown> : {};
  const path = fields.path ?? fields.file_path ?? fields.notebook_path;
  return typeof path === 'string' && path ? path : `call:${id}`;
}

function addCall(summary: StepRunSummary, name: string, input: unknown, id: string, status: StepRunStatus) {
  summary.count += 1;
  if (READ_TOOLS.has(name)) summary.read.add(targetOf(input, id));
  else if (name === 'apply_patch') {
    const edits = (input as { edits?: unknown } | null | undefined)?.edits;
    (Array.isArray(edits) ? edits : [undefined]).forEach((edit, index) => summary.edited.add(targetOf(edit, `${id}#${index}`)));
  } else if (EDIT_TOOLS.has(name)) summary.edited.add(targetOf(input, id));
  else if (SEARCH_TOOLS.has(name)) summary.searched += 1;
  else if (COMMAND_TOOLS.has(name)) summary.commands += 1;
  else summary.other += 1;
  if (status === 'failed') summary.failed += 1;
  if (STATUS_RANK[status] > STATUS_RANK[summary.status]) summary.status = status;
}

/** What one step card did and how it stands, from the tools it actually holds. */
export function summarizeStepRun(messages: readonly LoadedMessageDto[]): StepRunSummary {
  const summary = emptySummary();
  for (const message of messages) {
    if (message.nativeTool) {
      const tool = message.nativeTool;
      addCall(summary, tool.name, tool.arguments, tool.toolCallId, nativeStatusOf(tool));
      continue;
    }
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const use = block as ToolUseBlockDto & { tool_result?: LoadedMessageDto };
      addCall(summary, use.name, use.input, use.id, statusOf(use.tool_result, message.isStreaming ?? false));
    }
  }
  return summary;
}

/** A native call's outcome in the run's vocabulary; nothing is inferred from its text. */
function nativeStatusOf(tool: NativeToolProjection): StepRunStatus {
  switch (tool.status) {
    case 'done': return 'completed';
    case 'error': return 'failed';
    case 'declined': return 'declined';
    case 'running': return 'running';
    case 'unknown':
    case 'not_started': return 'unavailable';
  }
}

/**
 * One message's contribution, merged into the run being built, which it changes
 * and returns. Merging costs only the new message's calls, so a long run takes
 * one pass per message rather than re-summarising the whole run on every append.
 */
export function mergeStepRunSummaries(run: StepRunSummary, next: StepRunSummary): StepRunSummary {
  run.count += next.count;
  next.read.forEach(path => run.read.add(path));
  next.edited.forEach(path => run.edited.add(path));
  run.searched += next.searched;
  run.commands += next.commands;
  run.other += next.other;
  run.failed += next.failed;
  if (STATUS_RANK[next.status] > STATUS_RANK[run.status]) run.status = next.status;
  return run;
}

/**
 * True when an assistant entry is nothing but compact tool steps (no prose, no
 * thinking, no failure notice), so it can share a card with its neighbours.
 */
export function isStepOnlyMessage(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.Assistant || message.isApiErrorMessage) return false;
  // A native call is one compact step, drawn by NativeToolCard. A finished canvas write is the
  // document it saved, a card of its own in the conversation (CanvasDocumentCard).
  if (message.nativeTool) return !HIDDEN_NATIVE_TOOLS.has(message.nativeTool.name) && !canvasCardFacts(message.nativeTool);
  const content = message.message?.content;
  if (!isContentBlockArray(content) || content.length === 0) return false;
  return content.every(
    block => block.type === ContentBlockType.ToolUse && isStepTool((block as ToolUseBlockDto).name),
  );
}

/**
 * The text of a built-in reply that only called a tool: most models send it empty
 * or as a line break, and it draws nothing. It stays in the journal; as a row it
 * would only split the steps on both sides of it into runs of one.
 */
function isBlankNativeReply(message: LoadedMessageDto): boolean {
  if (message.runtimeId !== 'native' || message.type !== LoadedMessageType.Assistant || message.nativeTool) return false;
  const content: unknown = message.message?.content;
  return !content || (typeof content === 'string' && content.trim() === '');
}

function stepsIn(message: LoadedMessageDto): number {
  if (message.nativeTool) return 1;
  const content = message.message?.content;
  return isContentBlockArray(content) ? content.length : 0;
}

/**
 * Folds a send's reply into rows and step cards: each maximal run of
 * step-only messages becomes one `steps` item, everything else stays a row.
 * Order is untouched, and no message is edited; a native `update_plan` row and a
 * blank native reply are not items at all, because they draw nothing here.
 *
 * A run of one step is not a run: a card around the only call says "Edited 1
 * file · 1 step" where the row itself would say "Edited src/math.js". It is
 * drawn as the step's own row, and its details still open on click.
 */
export function groupStepRuns(messages: readonly LoadedMessageDto[]): BodyItem[] {
  const items: BodyItem[] = [];
  for (const message of messages) {
    if (message.nativeTool && HIDDEN_NATIVE_TOOLS.has(message.nativeTool.name)) continue;
    if (isBlankNativeReply(message)) continue;
    if (isStepOnlyMessage(message)) {
      const summary = summarizeStepRun([message]);
      const last = items[items.length - 1];
      if (last?.kind === 'steps') {
        last.messages.push(message);
        last.stepCount += stepsIn(message);
        last.summary = mergeStepRunSummaries(last.summary, summary);
      } else {
        items.push({ kind: 'steps', messages: [message], stepCount: stepsIn(message), summary });
      }
    } else {
      items.push({ kind: 'message', message });
    }
  }
  return items.map((item): BodyItem => item.kind === 'steps' && item.stepCount === 1
    ? { kind: 'message', message: item.messages[0] }
    : item);
}
