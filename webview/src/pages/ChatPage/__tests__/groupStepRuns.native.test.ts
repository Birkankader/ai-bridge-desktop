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
    // Reading and listing are reading; adding a search makes it exploration.
    expect(items[0].summary).toMatchObject({ kind: 'exploring', count: 3, status: 'completed' });
  });

  it('names a run of one kind after that kind, and reports a failure as the run status', () => {
    const editing = groupStepRuns([nativeTool('edit_file', 'done'), nativeTool('write_file', 'done')]);
    expect(editing[0].kind === 'steps' && editing[0].summary.kind).toBe('editing');
    const failed = groupStepRuns([nativeTool('edit_file', 'done'), nativeTool('write_file', 'error')]);
    expect(failed[0].kind === 'steps' && failed[0].summary.status).toBe('failed');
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
