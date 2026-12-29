/**
 * What one tool call looks like as a step: the single compact line that sits in
 * the stream (icon, verb, target, short result) and expands to the renderer's
 * full detail.
 *
 * This module only decides WHAT the line says. It returns i18n keys and values
 * rather than finished sentences, so it stays pure (no hooks, no i18n instance)
 * and the component translates it. Word order is the translation's business:
 * the target is a slot inside the sentence template, not a suffix.
 */
import type { ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto, NativeToolProjection } from '@/types';
import { countToolEditLines, nativePatchFiles } from '@/pages/ChatPage/changes/sessionChanges';
import { toolResultText, type ToolStatus } from './ToolRenderers/common/toolStatus';
import { isSameWorkingDir, relativeWorkingDir } from '@/shared';

export type StepIcon =
  | 'search' | 'file' | 'pencil' | 'terminal' | 'globe' | 'checklist' | 'agent' | 'plug' | 'bolt' | 'tool';

/** The short result at the end of the line. `text`/`time` are filled in by the component's formatting. */
export type StepResult =
  | { kind: 'running' }
  | { kind: 'awaitingApproval' }
  | { kind: 'awaitingAnswer' }
  | { kind: 'unfinished' }
  | { kind: 'notStarted' }
  | { kind: 'noResult' }
  | { kind: 'declined' }
  | { kind: 'failed'; detail: string }
  | { kind: 'applied'; time: string | null }
  | { kind: 'text'; key: string; values: Record<string, string | number> }
  | { kind: 'time'; time: string | null };

export interface StepSummary {
  icon: StepIcon;
  /** Sentence template under `chatTools:step.`; `{{target}}` marks where the target goes. */
  sentence: string;
  /** The thing the sentence is about (file name, command, pattern): drawn in the code font. */
  target: string;
  /** Hover text for the target when the drawn one is shortened: the full path. */
  targetTitle?: string;
  /** Quiet extra after the sentence: a directory, a description. */
  detail: string;
  /** Lines added and removed, for the tools that edit a file. */
  stat: { added: number; removed: number } | null;
  result: StepResult;
}

/** Tools that keep their full card: the user reads their content, it is not a side step. */
const FULL_CARD_TOOLS = new Set([
  'AskUserQuestion',
  'ExitPlanMode',
  'SendUserMessage',
  'Brief',
  'ReportFindings',
  'StructuredOutput',
]);

/** Whether this tool call is drawn as a compact step (everything except the full-card tools). */
export function isStepTool(toolName: string): boolean {
  return !FULL_CARD_TOOLS.has(toolName);
}

function str(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

function normalize(path: string): string {
  return path.replace(/\\/g, '/');
}

export function basenameOf(path: string): string {
  const parts = normalize(path).split('/').filter(Boolean);
  return parts.length > 0 ? parts[parts.length - 1] : path;
}

/**
 * The directory of a file path, relative to the working directory when it lies
 * inside it. "Inside" is judged by the shared working-directory helpers, so a
 * Windows path matches whichever way its drive letter, case and separators were
 * spelled.
 */
export function directoryOf(path: string, workingDirectory?: string | null): string {
  const full = normalize(path);
  const cut = full.lastIndexOf('/');
  const dir = cut > 0 ? full.slice(0, cut) : '';
  if (!dir) return '';
  if (workingDirectory) {
    if (isSameWorkingDir(dir, workingDirectory)) return '';
    const inside = relativeWorkingDir(dir, workingDirectory);
    if (inside !== null) return inside;
  }
  return dir;
}

/** The deepest directories kept when a path outside the project has to be shortened. */
const HINT_SEGMENTS = 2;

/**
 * A short hint for where a file lives: its directory relative to the project
 * when inside it (empty for the project's top level), otherwise the last few
 * directories behind an ellipsis, since the whole absolute path is a screenful.
 * The full path is for a tooltip.
 */
export function directoryHint(path: string, workingDirectory?: string | null): string {
  const dir = directoryOf(path, workingDirectory);
  if (!dir) return '';
  const inside = !!workingDirectory && relativeWorkingDir(normalize(path), workingDirectory) !== null;
  if (inside) return `${dir}/`;
  const parts = dir.split('/').filter(Boolean);
  return parts.length > HINT_SEGMENTS ? `…/${parts.slice(-HINT_SEGMENTS).join('/')}/` : `${dir}/`;
}

/**
 * A path as the tool named it, short: relative to the working directory when it
 * lies inside it (the project itself is "."), otherwise an absolute path longer
 * than a few directories keeps its last ones behind an ellipsis. A glob or a
 * relative path is left as it is.
 */
export function projectRelativePath(path: string, workingDirectory?: string | null): string {
  const full = normalize(path);
  if (workingDirectory) {
    const inside = relativeWorkingDir(full, workingDirectory);
    if (inside !== null) return inside;
    if (isSameWorkingDir(full, workingDirectory)) return '.';
  }
  const absolute = /^([A-Za-z]:)?\//.test(full);
  const parts = full.split('/').filter(Boolean);
  return absolute && parts.length > HINT_SEGMENTS + 1 ? `…/${parts.slice(-HINT_SEGMENTS).join('/')}` : full;
}

function firstLine(text: string): string {
  const line = text.split('\n').find(part => part.trim() !== '') ?? '';
  return line.trim();
}

function truncate(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function hostOf(url: string): string {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

/** Time of day (`HH:MM`, in the viewer's locale) of a message, or null when it has none. */
export function formatClock(timestamp: string | undefined, locale?: string): string | null {
  if (!timestamp) return null;
  const date = new Date(timestamp);
  if (Number.isNaN(date.getTime())) return null;
  try {
    return new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' }).format(date);
  } catch {
    return new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(date);
  }
}

function resultLineCount(text: string): number {
  return text.split('\n').filter(line => line.trim() !== '').length;
}

function mcpDisplayName(name: string): string {
  // mcp__server__tool_name -> "server: tool name"; the family namers need the renderer layer,
  // so the step keeps to what the id itself says.
  const [, server = '', ...rest] = name.split('__');
  const tool = rest.join('__').replace(/_/g, ' ');
  return server && tool ? `${server}: ${tool}` : name;
}

export interface DescribeStepOptions {
  toolUse: ToolUseBlockDto;
  toolResult?: LoadedMessageDto;
  status: ToolStatus;
  /** Used to show paths relative to the project. */
  workingDirectory?: string | null;
  /** The viewer's locale, for the clock. */
  locale?: string;
  /**
   * A shell command without its leading `cd`, in a workspace: the step names the
   * project in a tag, so the line need not spell out where the command runs.
   */
  shortCommand?: string;
  /** The permission card is waiting on this call: it has not started, whatever the stream says. */
  awaitingApproval?: boolean;
}

/**
 * The line for one tool call.
 *
 * Reads the call's input and (once there is one) its result; never throws on a
 * malformed input, since a step is drawn for every tool the CLI can name.
 */
export function describeToolStep(options: DescribeStepOptions): StepSummary {
  const { toolUse, toolResult, status, workingDirectory, locale, shortCommand, awaitingApproval = false } = options;
  const name = toolUse.name;
  const input = (toolUse.input && typeof toolUse.input === 'object' ? toolUse.input : {}) as Record<string, unknown>;
  const clock = formatClock(toolResult?.timestamp, locale);
  const resultText = toolResult ? toolResultText(toolResult) : '';

  // Same status-aware verbs as the native rows; a verb with no Active/Base
  // translation keeps its one sentence. A call with no result is not running (a
  // restart left it behind, or the turn ended): base form, "No result".
  const sentence = (verb: string) => (STATUS_VERBS.has(verb) ? stepSentence(verb, status, awaitingApproval) : verb);

  const base = (overrides: Partial<StepSummary>): StepSummary => ({
    icon: 'tool',
    sentence: sentence('generic'),
    target: name,
    detail: '',
    stat: null,
    result: baseResult(status, clock, toolResult, awaitingApproval),
    ...overrides,
  });

  switch (name) {
    case 'Read': {
      const path = str(input.file_path);
      const offset = typeof input.offset === 'number' ? input.offset : null;
      const limit = typeof input.limit === 'number' ? input.limit : null;
      let result = baseResult(status, clock, toolResult, awaitingApproval);
      if (status === 'success') {
        if (offset !== null && limit !== null) {
          result = { kind: 'text', key: 'lines', values: { from: offset, to: offset + limit - 1 } };
        } else if (resultText) {
          result = { kind: 'text', key: 'lineCount', values: { count: resultLineCount(resultText) } };
        }
      }
      return base({ icon: 'file', sentence: sentence('read'), target: basenameOf(path) || path, targetTitle: path || undefined, detail: directoryOf(path, workingDirectory), result });
    }
    case 'Edit':
    case 'MultiEdit':
    case 'Write':
    case 'NotebookEdit': {
      const path = str(input.file_path) || str(input.notebook_path);
      const counts = countToolEditLines(name, input, toolResult?.toolUseResult);
      const applied: StepResult = status === 'success' ? { kind: 'applied', time: clock } : baseResult(status, clock, toolResult, awaitingApproval);
      return base({
        icon: 'pencil',
        sentence: sentence(name === 'Write' ? 'write' : 'edit'),
        target: basenameOf(path) || path,
        targetTitle: path || undefined,
        detail: directoryOf(path, workingDirectory),
        stat: counts && status !== 'declined' && status !== 'error' ? counts : null,
        result: applied,
      });
    }
    case 'Bash':
    case 'PowerShell': {
      const command = shortCommand ?? str(input.command);
      return base({
        icon: 'terminal',
        sentence: sentence('bash'),
        target: truncate(firstLine(command), 120),
        detail: str(input.description),
      });
    }
    case 'Grep': {
      const where = str(input.path) || str(input.glob);
      let result = baseResult(status, clock, toolResult, awaitingApproval);
      if (status === 'success' && resultText) {
        const count = resultText.trim().toLowerCase().startsWith('no ')
          ? 0
          : Math.max(0, resultLineCount(resultText) - (/^found \d+/i.test(firstLine(resultText)) ? 1 : 0));
        result = { kind: 'text', key: 'results', values: { count } };
      }
      return base({ icon: 'search', sentence: sentence('grep'), target: str(input.pattern), detail: where ? projectRelativePath(where, workingDirectory) : '', result });
    }
    case 'Glob': {
      const found = (toolResult?.toolUseResult as { filenames?: unknown } | undefined)?.filenames;
      let result = baseResult(status, clock, toolResult, awaitingApproval);
      if (status === 'success') {
        const count = Array.isArray(found) ? found.length : resultText ? resultLineCount(resultText) : 0;
        result = { kind: 'text', key: 'files', values: { count } };
      }
      return base({ icon: 'search', sentence: sentence('glob'), target: str(input.pattern), detail: str(input.path) ? projectRelativePath(str(input.path), workingDirectory) : '', result });
    }
    case 'WebFetch':
      return base({ icon: 'globe', sentence: sentence('webFetch'), target: hostOf(str(input.url)), detail: '' });
    case 'WebSearch':
      return base({ icon: 'globe', sentence: sentence('webSearch'), target: str(input.query), detail: '' });
    case 'TodoWrite': {
      const todos = (Array.isArray(input.todos) ? input.todos : []).filter(
        (todo): todo is { content: string; status?: string; activeForm?: string } =>
          todo != null && typeof (todo as { content?: unknown }).content === 'string',
      );
      const done = todos.filter(todo => todo.status === 'completed').length;
      const next = todos.find(todo => todo.status === 'in_progress') ?? todos.find(todo => todo.status !== 'completed');
      const result: StepResult = status === 'success' || status === 'progress' || status === 'pending'
        ? { kind: 'text', key: 'todoProgress', values: { done, total: todos.length } }
        : baseResult(status, clock, toolResult, awaitingApproval);
      return base({ icon: 'checklist', sentence: sentence('todo'), target: '', detail: next ? truncate(next.content, 80) : '', result });
    }
    case 'Task':
    case 'Agent':
      return base({ icon: 'agent', sentence: sentence('agent'), target: str(input.description) || str(input.subagent_type) || name, detail: '' });
    case 'Skill':
      return base({ icon: 'bolt', sentence: sentence('skill'), target: str(input.skill) || name, detail: '' });
    case 'ToolSearch':
      return base({ icon: 'search', sentence: sentence('toolSearch'), target: '', detail: str(input.query) });
    case 'EnterPlanMode':
      return base({ icon: 'checklist', sentence: sentence('enterPlan'), target: '', detail: '' });
    default:
      if (name.startsWith('mcp__')) {
        return base({ icon: 'plug', sentence: sentence('mcp'), target: mcpDisplayName(name), detail: '' });
      }
      return base({});
  }
}

/** The result a tool with nothing more specific to say ends its line with. */
function baseResult(status: ToolStatus, clock: string | null, toolResult?: LoadedMessageDto, awaitingApproval = false): StepResult {
  if (awaitingApproval) return { kind: 'awaitingApproval' };
  switch (status) {
    case 'progress':
      return { kind: 'running' };
    case 'pending':
      return { kind: 'noResult' };
    case 'declined':
      return { kind: 'declined' };
    case 'error':
      return { kind: 'failed', detail: truncate(firstLine(toolResultText(toolResult)), 140) };
    case 'success':
    default:
      return { kind: 'time', time: clock };
  }
}

/**
 * The tool status a native call's projection reports, in the vocabulary the
 * compact lines already speak. Nothing is guessed: `unknown` and `not_started`
 * are "no result", not a success.
 */
export function nativeToolStatus(tool: NativeToolProjection): ToolStatus {
  switch (tool.status) {
    case 'running': return 'progress';
    case 'error': return 'error';
    case 'declined': return 'declined';
    case 'unknown':
    case 'not_started': return 'pending';
    case 'done': return 'success';
  }
}

/** A result field of a native tool call, when it is the type we expect. */
function field(result: unknown, key: string): unknown {
  return result && typeof result === 'object' ? (result as Record<string, unknown>)[key] : undefined;
}

function numberOf(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) ? value : null;
}

/** How many syntax errors the core's check after an edit says the edit added to one file. */
function addedSyntaxErrors(result: unknown): number {
  const syntax = field(result, 'syntax');
  return Math.max((numberOf(field(syntax, 'errors')) ?? 0) - (numberOf(field(syntax, 'errorsBefore')) ?? 0), 0);
}

/** An applied edit, or how many syntax errors it added when the check after it found some. */
function editResult(count: number, clock: string | null): StepResult {
  return count > 0 ? { kind: 'text', key: 'syntaxErrors', values: { count } } : { kind: 'applied', time: clock };
}

/** The absolute path a native call names, from its arguments or its preview. */
export function nativeToolPath(tool: NativeToolProjection): string {
  const preview = tool.preview ?? {};
  for (const source of [preview, tool.arguments]) {
    for (const key of ['path', 'file_path', 'notebook_path']) {
      const value = source[key];
      if (typeof value === 'string' && value !== '') return value;
    }
  }
  return '';
}

/** Native MCP names arrive as "server · tool"; the compact line says "server › tool". */
function nativeToolName(name: string): string {
  return name.includes(' · ') ? name.replace(' · ', ' › ') : name;
}

/**
 * The sentence key for a verb in the form the call's status asks for
 * (readability brief, "Step rows lie about status"):
 *  - running reads continuous ("Editing src/math.js"),
 *  - a finished call reads past ("Edited src/math.js"),
 *  - a failed or declined call keeps the base form ("Edit src/math.js"), which
 *    is what the status label beside it is about: `Failed · Edit …` says the
 *    edit did not happen, where `Edited …  Failed` claims it did.
 *  - a call with no result is not running either: `pending` means the turn ended
 *    before the call finished (Stop was pressed while a hook ran, or a restart
 *    left it behind), so it takes the base form and the label says "No result".
 *    `progress` is the only status that is still running.
 *  - a call waiting for approval has not started either: base form, and the
 *    caller replaces the trailing word with "Waiting for approval".
 *
 * Shared by the Claude and the native rows: one rule, whichever runtime drew it.
 */
export function stepSentence(verb: string, status: ToolStatus, awaitingApproval = false): string {
  if (awaitingApproval) return `${verb}Base`;
  if (status === 'progress') return `${verb}Active`;
  if (status === 'pending' || status === 'error' || status === 'declined') return `${verb}Base`;
  return verb;
}

/** The verbs whose translations carry both an Active and a Base form. */
const STATUS_VERBS = new Set(['read', 'edit', 'write', 'bash', 'grep', 'list', 'git', 'mcp', 'generic']);

export interface DescribeNativeStepOptions {
  tool: NativeToolProjection;
  workingDirectory?: string | null;
  /** The viewer's locale, for the clock. */
  locale?: string;
  /** Time of the row: what a completed call ends its line with. */
  timestamp?: string;
  /** The permission card is waiting on this call: it has not started yet. */
  awaitingApproval?: boolean;
}

/**
 * The line for one native tool call (read_file, list_files, search_files,
 * edit_file, write_file, run_command, the git readers and MCP tools).
 *
 * Paths are written relative to the project when the file is inside it; the
 * absolute path stays on the target as its tooltip and in the expanded detail.
 * Like `describeToolStep` it never throws on a malformed call.
 */
export function describeNativeToolStep(options: DescribeNativeStepOptions): StepSummary {
  const { tool, workingDirectory, locale, timestamp, awaitingApproval = false } = options;
  const args = tool.arguments ?? {};
  const preview = tool.preview ?? {};
  const status = nativeToolStatus(tool);
  // A call that never started (a hook refused it, or nothing prepared it) did not run: the row
  // keeps the base form and says so, rather than reading as if it were still going.
  const refused = tool.status === 'not_started';
  const clock = formatClock(timestamp, locale);
  const name = tool.name;
  const path = nativeToolPath(tool);
  const shownPath = path ? projectRelativePath(path, workingDirectory) : '';
  const sentence = (verb: string) => refused ? `${verb}Base` : stepSentence(verb, status, awaitingApproval);
  // A failed step stays closed, so its line carries the reason the tool gave.
  const reason = typeof tool.result === 'string' ? tool.result : field(tool.result, 'error');
  const failure = truncate(firstLine(typeof reason === 'string' ? reason : ''), 140);
  const outcome = (): StepResult => {
    if (refused) return { kind: 'notStarted' };
    const result = baseResult(status, clock, undefined, awaitingApproval);
    return result.kind === 'failed' ? { kind: 'failed', detail: failure } : result;
  };
  const base = (overrides: Partial<StepSummary>): StepSummary => ({
    icon: 'tool',
    sentence: sentence('generic'),
    target: nativeToolName(name),
    targetTitle: path || undefined,
    detail: '',
    stat: null,
    result: outcome(),
    ...overrides,
  });

  switch (name) {
    case 'read_file': {
      let result = outcome();
      if (status === 'success') {
        const content = field(tool.result, 'content');
        const offset = numberOf(args.offset) ?? 0;
        const total = numberOf(field(tool.result, 'totalBytes'));
        if (typeof content === 'string' && content) {
          result = { kind: 'text', key: 'lineCount', values: { count: resultLineCount(content) } };
        } else if (total !== null) {
          result = { kind: 'text', key: 'lines', values: { from: offset, to: offset + Math.max(total - offset, 0) } };
        }
      }
      return base({ icon: 'file', sentence: sentence('read'), target: shownPath || basenameOf(path), result });
    }
    case 'list_files': {
      const where = typeof args.path === 'string' && args.path ? args.path : '.';
      let result = outcome();
      if (status === 'success') {
        const content = field(tool.result, 'content');
        const count = typeof content === 'string' ? resultLineCount(content) : 0;
        result = { kind: 'text', key: 'files', values: { count } };
      }
      return base({ icon: 'file', sentence: sentence('list'), target: projectRelativePath(where, workingDirectory), result });
    }
    case 'search_files': {
      let result = outcome();
      if (status === 'success') {
        const matches = numberOf(field(tool.result, 'matchCount')) ?? 0;
        result = { kind: 'text', key: 'results', values: { count: matches } };
      }
      const where = typeof args.path === 'string' && args.path ? projectRelativePath(args.path, workingDirectory) : '';
      return base({
        icon: 'search',
        sentence: sentence('grep'),
        target: str(args.query),
        detail: typeof args.glob === 'string' ? args.glob : where,
        result,
      });
    }
    case 'search_code': {
      // A search by meaning: "Searched <the question>", where, and how many pieces it listed.
      let result = outcome();
      if (status === 'success') {
        const count = numberOf(field(tool.result, 'resultCount')) ?? 0;
        result = { kind: 'text', key: 'results', values: { count } };
      }
      const where = typeof args.path === 'string' && args.path ? projectRelativePath(args.path, workingDirectory) : '';
      return base({
        icon: 'search',
        sentence: sentence('grep'),
        target: str(args.query),
        detail: typeof args.glob === 'string' ? args.glob : where,
        result,
      });
    }
    case 'search_chats': {
      // The project's earlier chats: "Searched <the query>" and how many turns came back.
      let result = outcome();
      if (status === 'success') {
        const results = field(tool.result, 'results');
        result = { kind: 'text', key: 'results', values: { count: Array.isArray(results) ? results.length : 0 } };
      }
      return base({ icon: 'search', sentence: sentence('grep'), target: str(args.query), result });
    }
    case 'list_symbols': {
      // One file's outline: "Listed src/Map3D.java", the name it was narrowed to and its count.
      let result = outcome();
      if (status === 'success') {
        const count = numberOf(field(tool.result, 'symbolCount')) ?? 0;
        result = { kind: 'text', key: 'results', values: { count } };
      }
      return base({
        icon: 'search',
        sentence: sentence('list'),
        target: shownPath || basenameOf(path),
        detail: str(args.name),
        result,
      });
    }
    case 'find_definitions':
    case 'find_references': {
      // A name looked up across the project: "Searched render", where, and how many it found.
      let result = outcome();
      if (status === 'success') {
        const count = numberOf(field(tool.result, name === 'find_definitions' ? 'symbolCount' : 'referenceCount')) ?? 0;
        result = { kind: 'text', key: 'results', values: { count } };
      }
      const where = typeof args.path === 'string' && args.path ? projectRelativePath(args.path, workingDirectory) : '';
      return base({
        icon: 'search',
        sentence: sentence('grep'),
        target: str(args.name),
        detail: typeof args.glob === 'string' ? args.glob : where,
        result,
      });
    }
    case 'map_project': {
      // The project's most used files: "Listed .", the glob and how many files it listed.
      let result = outcome();
      if (status === 'success') {
        const count = numberOf(field(tool.result, 'fileCount')) ?? 0;
        result = { kind: 'text', key: 'files', values: { count } };
      }
      const where = typeof args.path === 'string' && args.path ? args.path : '.';
      return base({
        icon: 'search',
        sentence: sentence('list'),
        target: projectRelativePath(where, workingDirectory),
        detail: str(args.glob),
        result,
      });
    }
    case 'edit_file':
    case 'write_file': {
      const before = typeof preview.before === 'string' ? preview.before : '';
      const after = typeof preview.after === 'string' ? preview.after : '';
      const counts = after !== '' ? countToolEditLines('Edit', { old_string: before, new_string: after }, undefined) : null;
      return base({
        icon: 'pencil',
        // "Editing" while it runs, "Edited" once it did, "Edit" when it did not.
        sentence: sentence(name === 'write_file' ? 'write' : 'edit'),
        target: shownPath || basenameOf(path),
        stat: counts && status === 'success' ? counts : null,
        result: status === 'success' ? editResult(addedSyntaxErrors(tool.result), clock) : outcome(),
      });
    }
    case 'run_command': {
      const command = typeof args.command === 'string' ? args.command : '';
      let result = outcome();
      if (status === 'error') {
        const stderr = field(tool.result, 'stderr');
        result = { kind: 'failed', detail: truncate(firstLine(typeof stderr === 'string' ? stderr : ''), 140) || failure };
      }
      return base({
        icon: 'terminal',
        // A command that did not run says so; the base form ("Run …") plus the
        // status label read as if it had started.
        sentence: status === 'error' || status === 'declined'
          ? 'bashFailed'
          : sentence('bash'),
        target: truncate(firstLine(command), 120),
        result,
      });
    }
    case 'start_process': {
      const command = typeof args.command === 'string' ? args.command : '';
      return base({
        icon: 'terminal',
        // Starting a supervised process is not "running a command": it keeps running
        // after the turn, so the row says Start / Starting / Started.
        sentence: status === 'error' || status === 'declined'
          ? 'startProcessFailed'
          : sentence('startProcess'),
        target: truncate(firstLine(command), 120),
      });
    }
    case 'list_processes':
      return base({ icon: 'terminal', sentence: sentence('list'), target: '' });
    case 'read_process_output':
      return base({ icon: 'terminal', sentence: sentence('read'), target: str(args.processId) });
    case 'stop_process':
      return base({ icon: 'terminal', sentence: sentence('generic'), target: str(args.processId) });
    case 'git_status':
    case 'git_diff':
    case 'git_log': {
      const target = name === 'git_status' ? 'status' : name === 'git_diff' ? 'diff' : 'log';
      const file = typeof args.path === 'string' && args.path ? projectRelativePath(args.path, workingDirectory) : '';
      return base({ icon: 'search', sentence: sentence('git'), target, detail: file });
    }
    case 'git_add': {
      const paths = Array.isArray(args.paths) ? args.paths.filter((path): path is string => typeof path === 'string') : [];
      return base({
        icon: 'file',
        sentence: status === 'error' || status === 'declined'
          ? 'stageFailed'
          : sentence('stage'),
        target: paths.length > 0 ? paths.slice(0, 3).join(', ') : 'add',
        detail: paths.length > 3 ? `+${paths.length - 3}` : '',
      });
    }
    case 'git_commit': {
      const message = typeof args.message === 'string' ? firstLine(args.message) : '';
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined'
          ? 'commitFailed'
          : sentence('commit'),
        target: truncate(message, 120),
        detail: '',
      });
    }
    case 'git_create_branch':
      return base({
        icon: 'search',
        sentence: status === 'error' || status === 'declined'
          ? 'createBranchFailed'
          : sentence('createBranch'),
        target: typeof args.branch === 'string' ? args.branch : '',
      });
    case 'git_switch':
      return base({
        icon: 'search',
        sentence: status === 'error' || status === 'declined'
          ? 'switchBranchFailed'
          : sentence('switchBranch'),
        target: typeof args.branch === 'string' ? args.branch : '',
      });
    case 'web_fetch':
      return base({
        icon: 'globe',
        sentence: status === 'error' || status === 'declined'
          ? 'webFetchFailed'
          : sentence('webFetch'),
        target: truncate(typeof args.url === 'string' ? args.url : '', 120),
      });
    case 'web_search': {
      const hits = field(tool.result, 'results');
      const news = field(tool.result, 'newsResults');
      let result = outcome();
      if (status === 'success' && Array.isArray(hits)) {
        const count = hits.length + (Array.isArray(news) ? news.length : 0);
        result = { kind: 'text', key: 'results', values: { count } };
      }
      return base({
        icon: 'globe',
        sentence: status === 'error'
          ? 'webSearchFailed'
          : sentence('webSearch'),
        target: truncate(typeof args.query === 'string' ? args.query : '', 120),
        result,
      });
    }
    case 'update_plan':
      return base({ icon: 'checklist', sentence: 'todo', target: '' });
    case 'write_plan':
      return base({ icon: 'checklist', sentence: 'writePlan', target: '' });
    case 'canvas_write':
    case 'canvas_edit':
      return base({
        icon: 'pencil',
        sentence: status === 'error' || status === 'declined' ? 'canvasWriteFailed' : 'canvasWrite',
        target: truncate(str(args.title) || str(args.id), 120),
      });
    case 'canvas_read':
      return base({ icon: 'file', sentence: 'canvasRead', target: str(args.id) });
    case 'add_note':
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined' ? 'addNoteFailed' : 'addNote',
        target: truncate(str(args.text), 120),
      });
    case 'read_notes':
      return base({ icon: 'checklist', sentence: 'readNotes', target: str(args.query) });
    case 'set_memory':
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined' ? 'saveMemoryFailed' : 'saveMemory',
        target: str(args.key),
      });
    case 'delete_memory':
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined' ? 'deleteMemoryFailed' : 'deleteMemory',
        target: str(args.key),
      });
    case 'report_progress':
      return base({ icon: 'checklist', sentence: 'reportProgress', target: truncate(str(args.doing), 120) });
    case 'merge_task_results': {
      const ids = Array.isArray(args.task_ids) ? args.task_ids : [];
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined' ? 'mergeTasksFailed' : 'mergeTasks',
        target: String(ids.length),
      });
    }
    case 'propose_task_plan': {
      const steps = Array.isArray(args.steps) ? args.steps : [];
      return base({
        icon: 'checklist',
        sentence: status === 'error' || status === 'declined' ? 'proposeTaskPlanFailed' : 'proposeTaskPlan',
        target: String(steps.length),
      });
    }
    case 'read_plan':
      return base({ icon: 'checklist', sentence: 'readPlan', target: '' });
    case 'apply_patch': {
      const files = nativePatchFiles(preview);
      const edits = Array.isArray(args.edits) ? args.edits as Array<{ path?: unknown }> : [];
      const named = files.length > 0 ? files : edits;
      const names = [...new Set(named.map(file => basenameOf(str(file.path))).filter(Boolean))];
      const counts = files.reduce((total, file) => {
        const one = typeof file.after === 'string'
          ? countToolEditLines('Edit', { old_string: str(file.before), new_string: file.after }, undefined)
          : null;
        return one ? { added: total.added + one.added, removed: total.removed + one.removed } : total;
      }, { added: 0, removed: 0 });
      const written = field(tool.result, 'files');
      const patchSyntaxErrors = Array.isArray(written) ? written.reduce<number>((sum, file) => sum + addedSyntaxErrors(file), 0) : 0;
      return base({
        icon: 'pencil',
        sentence: sentence('edit'),
        // The names say it in every language; a long list ends in how many more.
        target: names.slice(0, 3).join(', ') + (names.length > 3 ? ` +${names.length - 3}` : ''),
        stat: files.length > 0 && status === 'success' ? counts : null,
        result: status === 'success' ? editResult(patchSyntaxErrors, clock) : outcome(),
      });
    }
    case 'ask_user': {
      const first = Array.isArray(preview.questions) ? (preview.questions as Array<{ question?: unknown }>)[0] : undefined;
      return base({ target: truncate(str(first?.question), 120) || name });
    }
    case 'offer_new_chat':
      return base({ target: truncate(str(args.title), 120) || name });
    case 'load_tools': {
      // The groups of held-back tools the agent loaded: "load_tools  canvas, screen".
      const groups = Array.isArray(args.groups) ? args.groups.filter((group): group is string => typeof group === 'string') : [];
      return base({ detail: groups.length > 0 ? groups.join(', ') : str(args.groups) });
    }
    default: {
      if (name.includes(' · ') || name.startsWith('mcp_') || name.startsWith('mcp__')) {
        return base({ icon: 'plug', sentence: sentence('mcp'), target: nativeToolName(name) });
      }
      return base({});
    }
  }
}
