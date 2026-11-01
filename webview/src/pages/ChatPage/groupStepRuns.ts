import { LoadedMessageType } from '@/dto/common';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isContentBlockArray, type LoadedMessageDto, type NativeToolProjection } from '@/types';
import { isStepTool } from './message-renderers/stepSummary';
import { toolStatus } from './message-renderers/ToolRenderers/common/toolStatus';

export type BodyItem =
  | { kind: 'message'; message: LoadedMessageDto }
  /** A run of consecutive messages that are nothing but tool steps, drawn as one card. */
  | { kind: 'steps'; messages: LoadedMessageDto[]; stepCount: number; summary: StepRunSummary };

/** The kinds of work a compact step card can be titled by. */
export type StepRunKind = 'reading' | 'searching' | 'exploring' | 'editing' | 'commands' | 'agentActivity';

/**
 * What the run is actually doing, from its recorded results:
 * `running` while a call has no result and the reply is still streaming,
 * `unavailable` when a call ended without a result, and the outcome states
 * otherwise. `completed` says only that every call has a successful result;
 * it never infers that the task itself succeeded.
 */
export type StepRunStatus = 'running' | 'failed' | 'declined' | 'unavailable' | 'completed';

export interface StepRunSummary {
  kind: StepRunKind;
  /** Compact operations in the run, the secondary figure beside the title. */
  count: number;
  status: StepRunStatus;
}

const READ_TOOLS = new Set(['Read', 'NotebookRead', 'read_file', 'list_files']);
const SEARCH_TOOLS = new Set(['Grep', 'Glob', 'WebSearch', 'WebFetch', 'ToolSearch', 'search_files', 'git_status', 'git_diff', 'git_log']);
const EDIT_TOOLS = new Set(['Edit', 'MultiEdit', 'Write', 'NotebookEdit', 'edit_file', 'write_file']);
const COMMAND_TOOLS = new Set(['Bash', 'PowerShell', 'run_command', 'start_process']);

/**
 * Looking around is one kind of work: reading a file, listing a folder and
 * searching the project are all exploring it. A run built from these is
 * "Exploring the project"; "Agent activity" stays for runs that mix in edits,
 * commands or other tools.
 */
const EXPLORING_KINDS = new Set<StepRunKind>(['reading', 'searching', 'exploring']);

/**
 * The native tools that are not part of a step run: `update_plan` is drawn as
 * the plan itself (NativePlanNotice), so its row is hidden while its journal
 * entry stays.
 */
const HIDDEN_NATIVE_TOOLS = new Set(['update_plan']);

const STATUS_RANK: Record<StepRunStatus, number> = {
  completed: 0, unavailable: 1, running: 2, declined: 3, failed: 4,
};

function kindOf(name: string): StepRunKind {
  if (READ_TOOLS.has(name)) return 'reading';
  if (SEARCH_TOOLS.has(name)) return 'searching';
  if (EDIT_TOOLS.has(name)) return 'editing';
  if (COMMAND_TOOLS.has(name)) return 'commands';
  return 'agentActivity';
}

/** The title two kinds of work share when one run holds both. */
function combineKinds(left: StepRunKind, right: StepRunKind): StepRunKind {
  if (left === right) return left;
  return EXPLORING_KINDS.has(left) && EXPLORING_KINDS.has(right) ? 'exploring' : 'agentActivity';
}

function statusOf(toolResult: LoadedMessageDto | undefined, isStreaming: boolean): StepRunStatus {
  switch (toolStatus(toolResult, isStreaming)) {
    case 'success': return 'completed';
    case 'error': return 'failed';
    case 'declined': return 'declined';
    case 'progress': return 'running';
    case 'pending': return 'unavailable';
  }
}

/** The title and status of one step card, from the tools it actually holds. */
export function summarizeStepRun(messages: readonly LoadedMessageDto[]): StepRunSummary {
  let kind: StepRunKind | null = null;
  let count = 0;
  let status: StepRunStatus = 'completed';
  for (const message of messages) {
    if (message.nativeTool) {
      count += 1;
      const thisKind = kindOf(message.nativeTool.name);
      kind = kind === null ? thisKind : combineKinds(kind, thisKind);
      const thisStatus = nativeStatusOf(message.nativeTool);
      if (STATUS_RANK[thisStatus] > STATUS_RANK[status]) status = thisStatus;
      continue;
    }
    const content = message.message?.content;
    if (!isContentBlockArray(content)) continue;
    for (const block of content) {
      if (block.type !== ContentBlockType.ToolUse) continue;
      const use = block as ToolUseBlockDto & { tool_result?: LoadedMessageDto };
      count += 1;
      const thisKind = kindOf(use.name);
      kind = kind === null ? thisKind : combineKinds(kind, thisKind);
      const thisStatus = statusOf(use.tool_result, message.isStreaming ?? false);
      if (STATUS_RANK[thisStatus] > STATUS_RANK[status]) status = thisStatus;
    }
  }
  return { kind: kind ?? 'agentActivity', count, status };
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
 * One message's contribution to a run, merged as the run is built. Merging is
 * O(1) in the number of earlier messages, so a long run costs one pass per
 * message rather than re-summarising the whole run on every append.
 */
export function mergeStepRunSummaries(left: StepRunSummary, right: StepRunSummary): StepRunSummary {
  return {
    kind: combineKinds(left.kind, right.kind),
    count: left.count + right.count,
    status: STATUS_RANK[right.status] > STATUS_RANK[left.status] ? right.status : left.status,
  };
}

/**
 * True when an assistant entry is nothing but compact tool steps (no prose, no
 * thinking, no failure notice), so it can share a card with its neighbours.
 */
export function isStepOnlyMessage(message: LoadedMessageDto): boolean {
  if (message.type !== LoadedMessageType.Assistant || message.isApiErrorMessage) return false;
  // A native call is one compact step, drawn by NativeToolCard.
  if (message.nativeTool) return !HIDDEN_NATIVE_TOOLS.has(message.nativeTool.name);
  const content = message.message?.content;
  if (!isContentBlockArray(content) || content.length === 0) return false;
  return content.every(
    block => block.type === ContentBlockType.ToolUse && isStepTool((block as ToolUseBlockDto).name),
  );
}

function stepsIn(message: LoadedMessageDto): number {
  if (message.nativeTool) return 1;
  const content = message.message?.content;
  return isContentBlockArray(content) ? content.length : 0;
}

/**
 * Folds a send's reply into rows and step cards: each maximal run of
 * step-only messages becomes one `steps` item, everything else stays a row.
 * Order is untouched, and no message is dropped or edited — a native
 * `update_plan` row is not an item at all, because the plan is drawn as itself.
 *
 * A run of one step is not a run: a card around the only call says "Editing
 * files · 1 step" where the row itself would say "Editing src/math.js". It is
 * drawn as the step's own row, and its details still open on click.
 */
export function groupStepRuns(messages: readonly LoadedMessageDto[]): BodyItem[] {
  const items: BodyItem[] = [];
  for (const message of messages) {
    if (message.nativeTool && HIDDEN_NATIVE_TOOLS.has(message.nativeTool.name)) continue;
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
