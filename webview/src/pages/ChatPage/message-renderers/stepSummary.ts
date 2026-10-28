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
import type { LoadedMessageDto } from '@/types';
import { countToolEditLines } from '@/pages/ChatPage/changes/sessionChanges';
import { toolResultText, type ToolStatus } from './ToolRenderers/common/toolStatus';
import { isSameWorkingDir, relativeWorkingDir } from '@/shared';

export type StepIcon =
  | 'search' | 'file' | 'pencil' | 'terminal' | 'globe' | 'checklist' | 'agent' | 'plug' | 'bolt' | 'tool';

/** The short result at the end of the line. `text`/`time` are filled in by the component's formatting. */
export type StepResult =
  | { kind: 'running' }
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
function relativePath(path: string, workingDirectory?: string | null): string {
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
}

/**
 * The line for one tool call.
 *
 * Reads the call's input and (once there is one) its result; never throws on a
 * malformed input, since a step is drawn for every tool the CLI can name.
 */
export function describeToolStep(options: DescribeStepOptions): StepSummary {
  const { toolUse, toolResult, status, workingDirectory, locale, shortCommand } = options;
  const name = toolUse.name;
  const input = (toolUse.input && typeof toolUse.input === 'object' ? toolUse.input : {}) as Record<string, unknown>;
  const clock = formatClock(toolResult?.timestamp, locale);
  const resultText = toolResult ? toolResultText(toolResult) : '';

  const base = (overrides: Partial<StepSummary>): StepSummary => ({
    icon: 'tool',
    sentence: 'generic',
    target: name,
    detail: '',
    stat: null,
    result: baseResult(status, clock, toolResult),
    ...overrides,
  });

  switch (name) {
    case 'Read': {
      const path = str(input.file_path);
      const offset = typeof input.offset === 'number' ? input.offset : null;
      const limit = typeof input.limit === 'number' ? input.limit : null;
      let result = baseResult(status, clock, toolResult);
      if (status === 'success') {
        if (offset !== null && limit !== null) {
          result = { kind: 'text', key: 'lines', values: { from: offset, to: offset + limit - 1 } };
        } else if (resultText) {
          result = { kind: 'text', key: 'lineCount', values: { count: resultLineCount(resultText) } };
        }
      }
      return base({ icon: 'file', sentence: 'read', target: basenameOf(path) || path, detail: directoryOf(path, workingDirectory), result });
    }
    case 'Edit':
    case 'MultiEdit':
    case 'Write':
    case 'NotebookEdit': {
      const path = str(input.file_path) || str(input.notebook_path);
      const counts = countToolEditLines(name, input, toolResult?.toolUseResult);
      const applied: StepResult = status === 'success' ? { kind: 'applied', time: clock } : baseResult(status, clock, toolResult);
      return base({
        icon: 'pencil',
        sentence: name === 'Write' ? 'write' : 'edit',
        target: basenameOf(path) || path,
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
        sentence: 'bash',
        target: truncate(firstLine(command), 120),
        detail: str(input.description),
      });
    }
    case 'Grep': {
      const where = str(input.path) || str(input.glob);
      let result = baseResult(status, clock, toolResult);
      if (status === 'success' && resultText) {
        const count = resultText.trim().toLowerCase().startsWith('no ')
          ? 0
          : Math.max(0, resultLineCount(resultText) - (/^found \d+/i.test(firstLine(resultText)) ? 1 : 0));
        result = { kind: 'text', key: 'results', values: { count } };
      }
      return base({ icon: 'search', sentence: 'grep', target: str(input.pattern), detail: where ? relativePath(where, workingDirectory) : '', result });
    }
    case 'Glob': {
      const found = (toolResult?.toolUseResult as { filenames?: unknown } | undefined)?.filenames;
      let result = baseResult(status, clock, toolResult);
      if (status === 'success') {
        const count = Array.isArray(found) ? found.length : resultText ? resultLineCount(resultText) : 0;
        result = { kind: 'text', key: 'files', values: { count } };
      }
      return base({ icon: 'search', sentence: 'glob', target: str(input.pattern), detail: str(input.path) ? relativePath(str(input.path), workingDirectory) : '', result });
    }
    case 'WebFetch':
      return base({ icon: 'globe', sentence: 'webFetch', target: hostOf(str(input.url)), detail: '' });
    case 'WebSearch':
      return base({ icon: 'globe', sentence: 'webSearch', target: str(input.query), detail: '' });
    case 'TodoWrite': {
      const todos = (Array.isArray(input.todos) ? input.todos : []).filter(
        (todo): todo is { content: string; status?: string; activeForm?: string } =>
          todo != null && typeof (todo as { content?: unknown }).content === 'string',
      );
      const done = todos.filter(todo => todo.status === 'completed').length;
      const next = todos.find(todo => todo.status === 'in_progress') ?? todos.find(todo => todo.status !== 'completed');
      const result: StepResult = status === 'success' || status === 'progress' || status === 'pending'
        ? { kind: 'text', key: 'todoProgress', values: { done, total: todos.length } }
        : baseResult(status, clock, toolResult);
      return base({ icon: 'checklist', sentence: 'todo', target: '', detail: next ? truncate(next.content, 80) : '', result });
    }
    case 'Task':
    case 'Agent':
      return base({ icon: 'agent', sentence: 'agent', target: str(input.description) || str(input.subagent_type) || name, detail: '' });
    case 'Skill':
      return base({ icon: 'bolt', sentence: 'skill', target: str(input.skill) || name, detail: '' });
    case 'ToolSearch':
      return base({ icon: 'search', sentence: 'toolSearch', target: '', detail: str(input.query) });
    case 'EnterPlanMode':
      return base({ icon: 'checklist', sentence: 'enterPlan', target: '', detail: '' });
    default:
      if (name.startsWith('mcp__')) {
        return base({ icon: 'plug', sentence: 'mcp', target: mcpDisplayName(name), detail: '' });
      }
      return base({});
  }
}

/** The result a tool with nothing more specific to say ends its line with. */
function baseResult(status: ToolStatus, clock: string | null, toolResult?: LoadedMessageDto): StepResult {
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
