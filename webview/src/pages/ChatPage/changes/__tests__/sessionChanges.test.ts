import { describe, it, expect, vi } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { buildUserDeclinedContent, type EngineEvent, type EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import { computeSessionChanges, countLines, summarizeSessionChanges } from '../sessionChanges';

// Counting wrapper: the cache's job is that a completed diff is never worked out twice.
const diffCalls = vi.hoisted(() => ({ count: 0 }));
vi.mock('unidiff', async (importOriginal) => {
  const actual = await importOriginal<{ diffAsText: (...args: unknown[]) => unknown }>();
  return {
    diffAsText: (...args: unknown[]) => {
      diffCalls.count += 1;
      return actual.diffAsText(...args);
    },
  };
});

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
  it('counts a native edit from its intent preview and result', () => {
    const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
      schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq,
      timestamp: '2026-10-30T00:00:00.000Z', event,
    });
    const messages = [{
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: [
        frame(1, { type: 'tool_call', toolCallId: 'n1', name: 'edit_file',
          arguments: { path: '/repo/a.ts', old_string: 'two', new_string: 'three' } }),
        frame(2, { type: 'tool_intent', toolCallId: 'n1', name: 'edit_file',
          arguments: { path: '/repo/a.ts', old_string: 'two', new_string: 'three' },
          preview: { tool: 'edit_file', path: '/repo/a.ts', before: 'one\ntwo\n', after: 'one\nthree\n', createsFile: false } }),
        frame(3, { type: 'tool_result', toolCallId: 'n1', name: 'edit_file',
          content: { path: '/repo/a.ts' }, isError: false, outcome: 'completed' }),
      ],
    } as unknown as LoadedMessageDto];
    expect(computeSessionChanges(messages)).toEqual([
      { path: '/repo/a.ts', added: 1, removed: 1, toolUseIds: ['n1'], status: 'applied' },
    ]);
  });

  it('a recorded native revert replaces the file net, and a full revert leaves no change', () => {
    const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
      schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq,
      timestamp: '2026-10-30T00:00:00.000Z', event,
    });
    const journal = (events: EngineEvent[]): LoadedMessageDto => ({
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: events.map((event, index) => frame(index + 1, event)),
    } as unknown as LoadedMessageDto);
    const edit: EngineEvent[] = [
      { type: 'tool_call', toolCallId: 'n1', name: 'edit_file',
        arguments: { path: '/repo/a.ts', old_string: 'two', new_string: 'three' } },
      { type: 'tool_intent', toolCallId: 'n1', name: 'edit_file',
        arguments: { path: '/repo/a.ts', old_string: 'two', new_string: 'three' },
        preview: { tool: 'edit_file', path: '/repo/a.ts', before: 'one\ntwo\n', after: 'one\nthree\n', createsFile: false } },
      { type: 'tool_result', toolCallId: 'n1', name: 'edit_file',
        content: { path: '/repo/a.ts' }, isError: false, outcome: 'completed' },
    ];
    const revert = (afterText: string | null): EngineEvent => ({
      type: 'native_apply', applyId: 'r1', kind: 'file_revert', files: [{
        path: '/repo/a.ts', displayPath: 'a.ts', fileLevel: afterText === 'one\ntwo\n', beforeText: 'one\ntwo\n', afterText,
      }],
    });

    // Whole file: the conversation has no net change left, so no summary row.
    expect(computeSessionChanges([journal([...edit, revert('one\ntwo\n')])])).toEqual([]);
    // Partial: the remaining difference is still a change.
    expect(computeSessionChanges([journal([...edit, revert('one\nthree\n')])])).toEqual([
      { path: '/repo/a.ts', added: 1, removed: 1, toolUseIds: ['n1'], status: 'applied', revertedTo: 'one\nthree\n' },
    ]);
  });

  it('does not show a native edit before its result exists', () => {    const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
      schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq,
      timestamp: '2026-10-30T00:00:00.000Z', event,
    });
    const messages = [{
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: [
        frame(1, { type: 'tool_call', toolCallId: 'n1', name: 'write_file',
          arguments: { path: '/repo/new.ts', content: 'a\nb\n' } }),
      ],
    } as unknown as LoadedMessageDto];
    expect(computeSessionChanges(messages)).toEqual([]);
  });

  it('merges a relative and a resolved native call into the path its intent preview resolved', () => {
    const frames = (events: EngineEvent[]): LoadedMessageDto => ({
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: events.map((event, index) => ({
        schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq: index + 1,
        timestamp: '2026-10-30T00:00:00.000Z', event,
      })),
    } as unknown as LoadedMessageDto);
    const messages = [frames([
      { type: 'tool_call', toolCallId: 'n1', name: 'write_file',
        arguments: { path: 'src/a.ts', content: 'a\nb\nc\n' } },
      { type: 'tool_intent', toolCallId: 'n1', name: 'write_file',
        arguments: { path: 'src/a.ts', content: 'a\nb\nc\n' },
        preview: { tool: 'write_file', path: 'D:/repo/src/a.ts', before: 'a\nb\n', after: 'a\nb\nc\n', createsFile: false } },
      { type: 'tool_result', toolCallId: 'n1', name: 'write_file',
        content: { path: 'D:/repo/src/a.ts' }, isError: false, outcome: 'completed' },
      { type: 'tool_call', toolCallId: 'n2', name: 'edit_file',
        arguments: { path: 'D:/repo/src/a.ts', old_string: 'b', new_string: 'B' } },
      { type: 'tool_intent', toolCallId: 'n2', name: 'edit_file',
        arguments: { path: 'D:/repo/src/a.ts', old_string: 'b', new_string: 'B' },
        preview: { tool: 'edit_file', path: 'D:/repo/src/a.ts', before: 'a\nb\nc\n', after: 'a\nB\nc\n', createsFile: false } },
      { type: 'tool_result', toolCallId: 'n2', name: 'edit_file',
        content: { path: 'D:/repo/src/a.ts' }, isError: false, outcome: 'completed' },
    ])];
    expect(computeSessionChanges(messages)).toEqual([
      { path: 'D:/repo/src/a.ts', added: 2, removed: 1, toolUseIds: ['n1', 'n2'], status: 'applied' },
    ]);
    // The original provider data still says what the model sent.
    expect((messages[0].nativeEvents![0].event as { arguments: Record<string, unknown> }).arguments.path).toBe('src/a.ts');
  });

  it('works out a large native replacement once and reuses it as unrelated text streams', () => {
    const before = Array.from({ length: 5000 }, (_, index) => `before ${index}`).join('\n');
    const after = Array.from({ length: 5000 }, (_, index) => `after ${index}`).join('\n');
    const journal = {
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: [
        { type: 'tool_call', toolCallId: 'big', name: 'write_file',
          arguments: { path: 'D:/repo/src/big.ts', content: after } },
        { type: 'tool_intent', toolCallId: 'big', name: 'write_file',
          arguments: { path: 'D:/repo/src/big.ts', content: after },
          preview: { tool: 'write_file', path: 'D:/repo/src/big.ts', before, after, createsFile: false } },
        { type: 'tool_result', toolCallId: 'big', name: 'write_file',
          content: { path: 'D:/repo/src/big.ts' }, isError: false, outcome: 'completed' },
      ].map((event, index): EngineEventEnvelope => ({
        schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq: index + 1,
        timestamp: '2026-10-30T00:00:00.000Z', event: event as EngineEvent,
      })),
    } as unknown as LoadedMessageDto;

    diffCalls.count = 0;
    const firstStarted = performance.now();
    expect(computeSessionChanges([journal])).toEqual([
      { path: 'D:/repo/src/big.ts', added: 5000, removed: 5000, toolUseIds: ['big'], status: 'applied' },
    ]);
    const firstMs = performance.now() - firstStarted;
    expect(diffCalls.count).toBe(1);

    // Every streamed frame projects a new messages array; the completed diff is reused.
    const started = performance.now();
    let streamed: LoadedMessageDto[] = [journal];
    for (let frame = 0; frame < 10; frame++) {
      streamed = projectNativeEvent(streamed, {
        schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq: 4 + frame,
        timestamp: '2026-10-30T00:00:01.000Z',
        event: { type: 'text_delta', messageId: 'answer', text: `${frame}` },
      });
      expect(computeSessionChanges(streamed)[0].added).toBe(5000);
    }
    const elapsed = performance.now() - started;
    expect(diffCalls.count).toBe(1);
    // Recomputing would cost about the first pass, ten times over.
    expect(elapsed).toBeLessThan(Math.max(500, firstMs));
    // The first pass alone can take longer than the default five seconds on a slow machine.
  }, 30_000);

  it('counts a fragment whose only difference is the final newline as unchanged', () => {
    const changes = computeSessionChanges([
      assistant('a1', {
        id: 't1',
        name: 'Edit',
        input: { file_path: '/p/a.ts', old_string: 'a', new_string: 'a\n' },
        result: { content: 'ok' },
      }),
    ]);
    expect(changes).toEqual([
      { path: '/p/a.ts', added: 0, removed: 0, toolUseIds: ['t1'], status: 'applied' },
    ]);
  });

  it('counts changed source lines that themselves look like diff headers', () => {
    const changes = computeSessionChanges([
      assistant('a1', {
        id: 't1',
        name: 'Edit',
        input: { file_path: '/p/a.ts', old_string: '--counter;\n', new_string: '++counter;\n' },
        result: { content: 'ok' },
      }),
    ]);
    expect(changes).toEqual([
      { path: '/p/a.ts', added: 1, removed: 1, toolUseIds: ['t1'], status: 'applied' },
    ]);
  });

  it('counts every hunk when the changed lines resemble a diff body and its headers', () => {
    const before = ['one', '--two;', '@@ -3 +3 @@', 'four', 'five', '++six;', 'seven', ''].join('\n');
    const after = ['one', '++two;', '@@ -3 +3 @@', 'four', 'five', '--six;', 'seven', ''].join('\n');
    const changes = computeSessionChanges([
      assistant('a1', {
        id: 't1',
        name: 'Edit',
        input: { file_path: '/p/a.ts', old_string: before, new_string: after },
        result: { content: 'ok' },
      }),
    ]);
    expect(changes).toEqual([
      { path: '/p/a.ts', added: 2, removed: 2, toolUseIds: ['t1'], status: 'applied' },
    ]);
  });

  it('files a declined relative-path edit under the path its approval preview resolved', () => {
    const frames = (events: EngineEvent[]): LoadedMessageDto => ({
      type: LoadedMessageType.System,
      uuid: 'native-journal:native-session',
      runtimeId: 'native',
      nativeEvents: events.map((event, index) => ({
        schemaVersion: 1, runtimeId: 'native', sessionId: 'native-session', runId: 'run', seq: index + 1,
        timestamp: '2026-10-30T00:00:00.000Z', event,
      })),
    } as unknown as LoadedMessageDto);
    const messages = [frames([
      { type: 'tool_call', toolCallId: 'n1', name: 'edit_file',
        arguments: { path: 'src/a.ts', old_string: 'b', new_string: 'B' } },
      { type: 'tool_intent', toolCallId: 'n1', name: 'edit_file',
        arguments: { path: 'src/a.ts', old_string: 'b', new_string: 'B' },
        preview: { tool: 'edit_file', path: 'D:/repo/src/a.ts', before: 'a\nb\n', after: 'a\nB\n', createsFile: false } },
      { type: 'tool_result', toolCallId: 'n1', name: 'edit_file',
        content: { path: 'D:/repo/src/a.ts' }, isError: false, outcome: 'completed' },
      { type: 'tool_call', toolCallId: 'n2', name: 'edit_file',
        arguments: { path: 'src/a.ts', old_string: 'B', new_string: 'C' } },
      { type: 'permission_requested', requestId: 'p1', toolCallId: 'n2', name: 'edit_file',
        arguments: { path: 'src/a.ts', old_string: 'B', new_string: 'C' },
        preview: { tool: 'edit_file', path: 'D:/repo/src/a.ts', before: 'a\nB\n', after: 'a\nC\n', createsFile: false } },
      { type: 'permission_resolved', requestId: 'p1', toolCallId: 'n2', approved: false },
      { type: 'tool_result', toolCallId: 'n2', name: 'edit_file',
        content: { error: 'The user declined this tool action.' }, isError: true },
    ])];
    expect(computeSessionChanges(messages)).toEqual([
      { path: 'D:/repo/src/a.ts', added: 1, removed: 1, toolUseIds: ['n1', 'n2'], status: 'applied' },
    ]);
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
