import { describe, expect, it } from 'vitest';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto, NativeToolProjection } from '@/types';
import { groupStepRuns, summarizeStepRun } from '../groupStepRuns';

function nativeTool(name: string, status: NativeToolProjection['status'], toolCallId = `call-${name}-${status}`): LoadedMessageDto {
  return {
    type: LoadedMessageType.Assistant,
    uuid: `native-tool:${toolCallId}`,
    runtimeId: 'native',
    timestamp: '2026-10-30T10:00:00.000Z',
    message: { role: MessageRole.Assistant, content: name },
    nativeTool: { toolCallId, name, arguments: {}, status },
  } as LoadedMessageDto;
}

/** The reply a model sends with its tool calls: no words, or only a line break. */
function blankReply(uuid: string, content: string | null): LoadedMessageDto {
  return {
    type: LoadedMessageType.Assistant,
    uuid,
    runtimeId: 'native',
    timestamp: '2026-10-30T10:00:01.000Z',
    message: { role: MessageRole.Assistant, content },
  } as LoadedMessageDto;
}

function prose(text: string): LoadedMessageDto {
  return {
    type: LoadedMessageType.Assistant,
    uuid: `prose-${text}`,
    timestamp: '2026-10-30T10:00:01.000Z',
    message: { role: MessageRole.Assistant, content: text },
  } as LoadedMessageDto;
}

describe('native tool steps in a run', () => {
  it('folds consecutive native calls into one step card, titled by their real kinds', () => {
    const items = groupStepRuns([
      nativeTool('read_file', 'done', 'a'),
      nativeTool('list_files', 'done', 'b'),
      nativeTool('search_files', 'done', 'c'),
    ]);
    expect(items).toHaveLength(1);
    expect(items[0].kind).toBe('steps');
    if (items[0].kind !== 'steps') return;
    expect(items[0].messages.map(message => message.nativeTool?.name)).toEqual(['read_file', 'list_files', 'search_files']);
    expect(items[0].summary).toMatchObject({ count: 3, searched: 2, status: 'completed' });
    expect(items[0].summary.read.size).toBe(1);
  });

  it('folds the calls of many replies into one card when the replies said nothing', () => {
    const reads = Array.from({ length: 6 }, (_, index) => {
      const read = nativeTool('read_file', 'done', `read-${index}`);
      read.nativeTool!.arguments = { path: 'output/big-output.txt', offset: index * 32768 };
      return read;
    });
    const items = groupStepRuns(reads.flatMap((read, index) => [
      blankReply(`reply-${index}`, index % 2 ? '\n' : ''), read,
    ]));
    expect(items).toHaveLength(1);
    if (items[0].kind !== 'steps') throw new Error('Expected one step card');
    expect(items[0].stepCount).toBe(6);
    expect(items[0].summary.read.size).toBe(1);
  });

  it('keeps a reply with words between two runs, and a blank row is no row at all', () => {
    const items = groupStepRuns([
      nativeTool('read_file', 'done', 'a'), nativeTool('read_file', 'done', 'b'),
      { ...prose('Found it.'), runtimeId: 'native' },
      blankReply('blank', null),
    ]);
    expect(items.map(item => item.kind)).toEqual(['steps', 'message']);
  });

  it('reports a failure as the run status and counts it', () => {
    const failed = groupStepRuns([nativeTool('edit_file', 'done'), nativeTool('write_file', 'error')]);
    expect(failed[0].kind === 'steps' && failed[0].summary).toMatchObject({ status: 'failed', failed: 1 });
    // A lone call is drawn as its own row, so its status is read from the summary.
    expect(summarizeStepRun([nativeTool('run_command', 'declined')]).status).toBe('declined');
    expect(summarizeStepRun([nativeTool('run_command', 'running')]).status).toBe('running');
  });

  it('draws a single native call as its own row, not as a one-step card', () => {
    const single = nativeTool('edit_file', 'done');
    expect(groupStepRuns([single])).toEqual([{ kind: 'message', message: single }]);
  });

  it('never folds substantive prose into a step card', () => {
    const items = groupStepRuns([nativeTool('read_file', 'done', 'a'), nativeTool('list_files', 'done', 'b'), prose('Here is what I found.')]);
    expect(items.map(item => item.kind)).toEqual(['steps', 'message']);
  });

  it('hides the update_plan row it draws as the plan, keeping the neighbours in one run', () => {
    const items = groupStepRuns([
      nativeTool('read_file', 'done', 'a'),
      nativeTool('update_plan', 'done', 'plan'),
      nativeTool('edit_file', 'done', 'b'),
    ]);
    expect(items).toHaveLength(1);
    if (items[0].kind !== 'steps') return;
    expect(items[0].messages.map(message => message.nativeTool?.name)).toEqual(['read_file', 'edit_file']);
  });

  it('summarizes an unknown native outcome as unavailable, never as a success', () => {
    const summary = summarizeStepRun([nativeTool('read_file', 'unknown')]);
    expect(summary.status).toBe('unavailable');
  });
});
