import { describe, it, expect } from 'vitest';
import { ContentBlockType, ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import type { LoadedMessageDto } from '@/types';
import { buildUserDeclinedContent } from '@/shared';
import { describeToolStep, directoryHint, directoryOf, formatClock, isStepTool } from '../stepSummary';
import { toolStatus } from '../ToolRenderers/common/toolStatus';

const CWD = 'C:\\work\\ai-bridge';

function call(name: string, input: Record<string, unknown>): ToolUseBlockDto {
  return Object.assign(new ToolUseBlockDto(), { type: ContentBlockType.ToolUse, id: 'toolu_1', name, input });
}

function result(content: unknown, extra: { isError?: boolean; toolUseResult?: unknown; timestamp?: string } = {}): LoadedMessageDto {
  return {
    timestamp: extra.timestamp,
    toolUseResult: extra.toolUseResult,
    message: { content: [{ type: ContentBlockType.ToolResult, tool_use_id: 'toolu_1', content, is_error: extra.isError }] },
  } as unknown as LoadedMessageDto;
}

function describeIt(toolUse: ToolUseBlockDto, toolResult?: LoadedMessageDto, streaming = false) {
  const status = toolStatus(toolResult, streaming);
  return describeToolStep({ toolUse, toolResult, status, workingDirectory: CWD, locale: 'en-US' });
}

describe('isStepTool', () => {
  it('keeps the tools the user reads as the answer out of the steps', () => {
    for (const name of ['AskUserQuestion', 'ExitPlanMode', 'SendUserMessage', 'ReportFindings']) expect(isStepTool(name)).toBe(false);
    for (const name of ['Read', 'Edit', 'Bash', 'TodoWrite', 'mcp__a__b', 'SomethingNew']) expect(isStepTool(name)).toBe(true);
  });
});

describe('path helpers', () => {
  it('shows a directory relative to the project when it lies inside it, whatever the slashes', () => {
    expect(directoryOf('C:\\work\\ai-bridge\\webview\\src\\a.ts', CWD)).toBe('webview/src');
    expect(directoryOf('C:/work/ai-bridge/a.ts', CWD)).toBe('');
    expect(directoryOf('/other/place/a.ts', CWD)).toBe('/other/place');
  });

  it('judges "inside the project" case-insensitively on Windows, as the rest of the app does', () => {
    expect(directoryOf('c:\\Work\\AI-Bridge\\webview\\a.ts', CWD)).toBe('webview');
    expect(directoryOf('C:/WORK/ai-bridge/a.ts', CWD)).toBe('');
  });

  it('gives a short hint of where a file lives: relative inside the project, the last directories outside it', () => {
    expect(directoryHint('C:\\work\\ai-bridge\\webview\\src\\a.ts', CWD)).toBe('webview/src/');
    expect(directoryHint('C:\\work\\ai-bridge\\a.ts', CWD)).toBe('');
    expect(directoryHint('C:\\Users\\me\\AppData\\Local\\Temp\\scratch\\proj\\src\\auth.ts', CWD)).toBe('…/proj/src/');
    expect(directoryHint('/etc/hosts', CWD)).toBe('/etc/');
    expect(directoryHint('/a/b/c.ts', null)).toBe('/a/b/');
  });

  it('formats the clock and returns null for a message with no usable time', () => {
    expect(formatClock('2026-10-27T14:05:00.000Z', 'en-US')).toMatch(/\d{1,2}:05/);
    expect(formatClock(undefined)).toBeNull();
    expect(formatClock('not a date')).toBeNull();
  });
});

describe('describeToolStep', () => {
  it('reads a Read call as file, folder and the lines asked for', () => {
    const step = describeIt(
      call('Read', { file_path: 'C:\\work\\ai-bridge\\webview\\src\\catalog.tsx', offset: 320, limit: 53 }),
      result('lines'),
    );
    expect(step).toMatchObject({ icon: 'file', sentence: 'read', target: 'catalog.tsx', detail: 'webview/src' });
    expect(step.result).toEqual({ kind: 'text', key: 'lines', values: { from: 320, to: 372 } });
  });

  it('counts the lines of a whole-file Read from its output', () => {
    const step = describeIt(call('Read', { file_path: '/repo/a.ts' }), result('     1\tone\n     2\ttwo\n'));
    expect(step.result).toEqual({ kind: 'text', key: 'lineCount', values: { count: 2 } });
  });

  it('shows an edit with its line counts and when it was applied', () => {
    const step = describeIt(
      call('Edit', { file_path: 'C:/work/ai-bridge/src/a.ts', old_string: 'x', new_string: 'y' }),
      result('ok', { timestamp: '2026-10-27T14:05:00.000Z', toolUseResult: { structuredPatch: [{ lines: ['-a', '-b', '+c'] }] } }),
    );
    expect(step).toMatchObject({ icon: 'pencil', sentence: 'edit', target: 'a.ts', detail: 'src', stat: { added: 1, removed: 2 } });
    expect(step.result.kind).toBe('applied');
  });

  it('shows a declined edit with no counts and a failed one with its first error line', () => {
    const edit = call('Edit', { file_path: '/repo/a.ts', old_string: 'x', new_string: 'y' });
    const declined = describeIt(edit, result(buildUserDeclinedContent(), { isError: true }));
    expect(declined.stat).toBeNull();
    expect(declined.result).toEqual({ kind: 'declined' });

    const failed = describeIt(edit, result('\nFile not found\nmore', { isError: true }));
    expect(failed.stat).toBeNull();
    expect(failed.result).toEqual({ kind: 'failed', detail: 'File not found' });
  });

  it('says a call is running while its reply streams and has no result after it stopped', () => {
    const bash = call('Bash', { command: 'ls' });
    expect(describeIt(bash, undefined, true).result).toEqual({ kind: 'running' });
    expect(describeIt(bash, undefined, false).result).toEqual({ kind: 'noResult' });
  });

  it('names a shell command by its first line and keeps the description as the detail', () => {
    const step = describeIt(call('Bash', { command: '\nbash ./scripts/build.sh wv-test\nsecond line', description: 'Runs the tests' }), result('ok'));
    expect(step).toMatchObject({ icon: 'terminal', sentence: 'bash', target: 'bash ./scripts/build.sh wv-test', detail: 'Runs the tests' });
  });

  it('shows the place of a search relative to the project, or its last directories when it is elsewhere', () => {
    const where = (path: string, workingDirectory?: string | null) =>
      describeToolStep({
        toolUse: call('Grep', { pattern: 'x', path }), status: 'success', workingDirectory, locale: 'en-US',
        toolResult: result('Found 1 file\na.ts'),
      }).detail;
    // No project known: a long absolute path keeps its last directories.
    expect(where('C:\\work\\ai-bridge\\webview\\src')).toBe('…/webview/src');
    expect(where('C:\\work\\ai-bridge\\webview\\src', CWD)).toBe('webview/src');
    expect(where('c:/WORK/ai-bridge/webview/src', CWD)).toBe('webview/src');
    expect(where('C:\\work\\ai-bridge', CWD)).toBe('.');
    expect(where('C:\\Users\\me\\AppData\\Local\\Temp\\scratch\\proj\\src', CWD)).toBe('…/proj/src');
    expect(where('src/**/*.ts', CWD)).toBe('src/**/*.ts');
  });

  it('summarises a search by its pattern, place and number of results', () => {
    const step = describeIt(call('Grep', { pattern: 'findSettings', path: 'C:/work/ai-bridge/webview/src' }), result('Found 2 files\na.ts\nb.ts'));
    expect(step).toMatchObject({ icon: 'search', sentence: 'grep', target: 'findSettings', detail: 'webview/src' });
    expect(step.result).toEqual({ kind: 'text', key: 'results', values: { count: 2 } });
    expect(describeIt(call('Grep', { pattern: 'zzz' }), result('No matches found')).result).toEqual({ kind: 'text', key: 'results', values: { count: 0 } });
  });

  it('counts the files a glob found from the structured result', () => {
    const step = describeIt(call('Glob', { pattern: '**/*.ts' }), result('', { toolUseResult: { filenames: ['a', 'b', 'c'] } }));
    expect(step.result).toEqual({ kind: 'text', key: 'files', values: { count: 3 } });
  });

  it('reports a to-do list as progress, with the item in progress as the detail', () => {
    const step = describeIt(
      call('TodoWrite', { todos: [
        { content: 'one', status: 'completed' },
        { content: 'two', status: 'in_progress' },
        { content: 'three', status: 'pending' },
      ] }),
      result('ok'),
    );
    expect(step).toMatchObject({ icon: 'checklist', sentence: 'todo', target: '', detail: 'two' });
    expect(step.result).toEqual({ kind: 'text', key: 'todoProgress', values: { done: 1, total: 3 } });
  });

  it('names an MCP call by server and tool, and an unknown tool by itself', () => {
    expect(describeIt(call('mcp__github__create_issue', {}), result('ok'))).toMatchObject({ icon: 'plug', sentence: 'mcp', target: 'github: create issue' });
    expect(describeIt(call('SomethingNew', {}), result('ok'))).toMatchObject({ icon: 'tool', sentence: 'generic', target: 'SomethingNew' });
  });

  it('never throws on an input that is not what the tool usually sends', () => {
    expect(() => describeIt(call('Edit', { file_path: 42 }))).not.toThrow();
    expect(() => describeIt(Object.assign(call('Bash', {}), { input: null as unknown as Record<string, unknown> }))).not.toThrow();
    expect(() => describeIt(call('TodoWrite', { todos: 'nope' }))).not.toThrow();
  });
});
