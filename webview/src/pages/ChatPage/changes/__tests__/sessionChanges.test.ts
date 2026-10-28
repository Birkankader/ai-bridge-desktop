import { describe, it, expect } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { buildUserDeclinedContent } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { computeSessionChanges, countLines, summarizeSessionChanges } from '../sessionChanges';

interface ToolSpec {
  id: string;
  name: string;
  input: Record<string, unknown>;
  /** The merged result, as ChatPage hands it down on `tool_use.tool_result`. */
  result?: { content?: unknown; isError?: boolean; toolUseResult?: unknown };
}

function assistant(uuid: string, ...tools: ToolSpec[]): LoadedMessageDto {
  return {
    uuid,
    type: LoadedMessageType.Assistant,
    message: {
      role: MessageRole.Assistant,
      content: tools.map(tool => ({
        type: 'tool_use',
        id: tool.id,
        name: tool.name,
        input: tool.input,
        ...(tool.result ? { tool_result: resultMessage(tool.id, tool.result) } : {}),
      })),
    },
  } as unknown as LoadedMessageDto;
}

function resultMessage(toolUseId: string, result: NonNullable<ToolSpec['result']>): LoadedMessageDto {
  return {
    uuid: `result-${toolUseId}`,
    type: LoadedMessageType.User,
    toolUseResult: result.toolUseResult,
    message: {
      role: MessageRole.User,
      content: [{ type: 'tool_result', tool_use_id: toolUseId, content: result.content ?? 'ok', is_error: result.isError }],
    },
  } as unknown as LoadedMessageDto;
}

const patch = (...lines: string[]) => [{ oldStart: 1, oldLines: 1, newStart: 1, newLines: 1, lines }];

describe('countLines', () => {
  it('counts a trailing newline as the end of the last line, not another line', () => {
    expect(countLines('')).toBe(0);
    expect(countLines('a')).toBe(1);
    expect(countLines('a\n')).toBe(1);
    expect(countLines('a\nb')).toBe(2);
    expect(countLines('a\nb\n')).toBe(2);
    expect(countLines(undefined)).toBe(0);
  });
});

describe('computeSessionChanges', () => {
  it('returns nothing for a conversation without file edits', () => {
    const messages = [
      assistant('a1', { id: 't1', name: 'Read', input: { file_path: '/repo/a.ts' } }),
      assistant('a2', { id: 't2', name: 'Bash', input: { command: 'ls' } }),
    ];
    expect(computeSessionChanges(messages)).toEqual([]);
  });

  it('counts an Edit from the CLI structured patch', () => {
    const messages = [assistant('a1', {
      id: 't1', name: 'Edit',
      input: { file_path: '/repo/src/a.ts', old_string: 'x', new_string: 'y' },
      result: { toolUseResult: { structuredPatch: patch(' keep', '-old one', '-old two', '+new one', '+new two', '+new three') } },
    })];
    expect(computeSessionChanges(messages)).toEqual([
      { path: '/repo/src/a.ts', added: 3, removed: 2, toolUseIds: ['t1'], status: 'applied' },
    ]);
  });

  it('falls back to the call input when the result carries no patch', () => {
    const messages = [assistant('a1', {
      id: 't1', name: 'Edit',
      input: { file_path: '/repo/a.ts', old_string: 'one\ntwo\nthree', new_string: 'one\n2\nthree\nfour' },
      result: { toolUseResult: undefined },
    })];
    const [change] = computeSessionChanges(messages);
    expect(change).toMatchObject({ added: 2, removed: 1, status: 'applied' });
  });

  it('counts a Write to a new file as all additions and an overwrite from its patch', () => {
    const messages = [
      assistant('a1', {
        id: 'new', name: 'Write',
        input: { file_path: '/repo/new.ts', content: 'a\nb\nc\n' },
        result: { toolUseResult: { type: 'create', structuredPatch: [] } },
      }),
      assistant('a2', {
        id: 'old', name: 'Write',
        input: { file_path: '/repo/old.ts', content: 'a\nB\nc\n' },
        result: { toolUseResult: { type: 'update', structuredPatch: patch(' a', '-b', '+B', ' c') } },
      }),
    ];
    expect(computeSessionChanges(messages)).toEqual([
      { path: '/repo/new.ts', added: 3, removed: 0, toolUseIds: ['new'], status: 'applied' },
      { path: '/repo/old.ts', added: 1, removed: 1, toolUseIds: ['old'], status: 'applied' },
    ]);
  });

  it('sums the edits of a MultiEdit and reads NotebookEdit from its notebook path', () => {
    const messages = [
      assistant('a1', {
        id: 'multi', name: 'MultiEdit',
        input: { file_path: '/repo/m.ts', edits: [{ old_string: 'a', new_string: 'b' }, { old_string: 'c\nd', new_string: 'e' }] },
        result: {},
      }),
      assistant('a2', {
        id: 'nb', name: 'NotebookEdit',
        input: { notebook_path: '/repo/n.ipynb', new_source: 'print(1)\nprint(2)\n', edit_mode: 'replace' },
        result: {},
      }),
    ];
    expect(computeSessionChanges(messages)).toEqual([
      { path: '/repo/m.ts', added: 2, removed: 3, toolUseIds: ['multi'], status: 'applied' },
      { path: '/repo/n.ipynb', added: 2, removed: 0, toolUseIds: ['nb'], status: 'applied' },
    ]);
  });

  it('merges several edits of one file, in call order, and treats both slash styles as one file', () => {
    const messages = [
      assistant('a1', { id: 't1', name: 'Edit', input: { file_path: 'C:\\repo\\a.ts', old_string: 'a', new_string: 'b' }, result: { toolUseResult: { structuredPatch: patch('-a', '+b') } } }),
      assistant('a2', { id: 't2', name: 'Edit', input: { file_path: 'C:/repo/a.ts', old_string: 'b', new_string: 'c\nd' }, result: { toolUseResult: { structuredPatch: patch('-b', '+c', '+d') } } }),
    ];
    expect(computeSessionChanges(messages)).toEqual([
      { path: 'C:\\repo\\a.ts', added: 3, removed: 2, toolUseIds: ['t1', 't2'], status: 'applied' },
    ]);
  });

  describe('status', () => {
    const edit = (id: string, result?: ToolSpec['result']) => assistant(`m-${id}`, {
      id, name: 'Edit', input: { file_path: '/repo/a.ts', old_string: 'a', new_string: 'b' }, result,
    });

    it('is pending while a call has no result, and rejected once the turn is settled without one', () => {
      expect(computeSessionChanges([edit('t1')])[0].status).toBe('pending');
      expect(computeSessionChanges([edit('t1')], { settled: true })[0].status).toBe('rejected');
    });

    it('is rejected for a declined call and for a failed one, and counts neither', () => {
      const declined = computeSessionChanges([edit('t1', { content: buildUserDeclinedContent(), isError: true })]);
      expect(declined).toEqual([{ path: '/repo/a.ts', added: 0, removed: 0, toolUseIds: ['t1'], status: 'rejected' }]);
      const failed = computeSessionChanges([edit('t1', { content: 'File not found', isError: true })]);
      expect(failed[0]).toMatchObject({ added: 0, removed: 0, status: 'rejected' });
    });

    it('is applied when any call went through, and pending when one is still waiting', () => {
      const mixed = computeSessionChanges([
        edit('t1', { content: 'File not found', isError: true }),
        edit('t2', { toolUseResult: { structuredPatch: patch('-a', '+b') } }),
      ]);
      expect(mixed[0]).toMatchObject({ status: 'applied', added: 1, removed: 1, toolUseIds: ['t1', 't2'] });

      const waiting = computeSessionChanges([
        edit('t1', { toolUseResult: { structuredPatch: patch('-a', '+b') } }),
        edit('t2'),
      ]);
      expect(waiting[0].status).toBe('pending');
    });
  });

  it('reads results from raw transcripts, where they are later user entries', () => {
    const messages = [
      assistant('a1', { id: 't1', name: 'Edit', input: { file_path: '/repo/a.ts', old_string: 'a', new_string: 'b' } }),
      {
        uuid: 'u1',
        type: LoadedMessageType.User,
        toolUseResult: { structuredPatch: patch('-a', '+b', '+c') },
        message: { role: MessageRole.User, content: [{ type: 'tool_result', tool_use_id: 't1', content: 'ok' }] },
      } as unknown as LoadedMessageDto,
    ];
    expect(computeSessionChanges(messages)).toEqual([
      // The raw result entry carries the CLI's patch, which wins over the call's own input.
      { path: '/repo/a.ts', added: 2, removed: 1, toolUseIds: ['t1'], status: 'applied' },
    ]);
  });

  it('ignores tool calls with no file path and does not count the same call twice', () => {
    const call: ToolSpec = { id: 't1', name: 'Edit', input: { file_path: '/repo/a.ts', old_string: 'a', new_string: 'b' }, result: {} };
    const messages = [
      assistant('a1', call, { id: 't2', name: 'Edit', input: { old_string: 'a', new_string: 'b' } }),
      assistant('a1-again', call),
    ];
    const changes = computeSessionChanges(messages);
    expect(changes).toHaveLength(1);
    expect(changes[0].toolUseIds).toEqual(['t1']);
  });
});

describe('summarizeSessionChanges', () => {
  it('counts the files that changed or are about to, not the rejected ones', () => {
    expect(summarizeSessionChanges([
      { path: 'a', added: 5, removed: 3, toolUseIds: ['1'], status: 'applied' },
      { path: 'b', added: 12, removed: 0, toolUseIds: ['2'], status: 'pending' },
      { path: 'c', added: 0, removed: 0, toolUseIds: ['3'], status: 'rejected' },
    ])).toEqual({ files: 2, added: 17, removed: 3, pending: 1 });
  });
});
