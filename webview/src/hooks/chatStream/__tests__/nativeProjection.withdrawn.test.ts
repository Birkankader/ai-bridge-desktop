import { describe, expect, it } from 'vitest';
import { prependNativeHistory, projectNativeEvent, projectNativeHistory } from '../nativeProjection';
import { i18n } from '@/i18n';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '@/types';

let counter = 0;
const rec = (run: string, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: run, seq: ++counter,
  timestamp: '2026-11-05T00:00:00.000Z', event,
});

/** Two turns, a restore, the second turn withdrawn, and the same message sent again. */
function journal(): EngineEventEnvelope[] {
  counter = 0;
  return [
    rec('run-a', { type: 'turn_started', messageId: 'm1', content: 'first' }),
    rec('run-a', { type: 'assistant_message', messageId: 'a1', text: 'first answer' }),
    rec('run-a', { type: 'turn_ended', status: 'completed' }),
    rec('run-b', { type: 'turn_started', messageId: 'm2', content: 'second' }),
    rec('run-b', { type: 'prompt_context', rules: [{ path: '/workspace/AGENTS.md', bytes: 4, truncated: false }], skipped: [] }),
    rec('run-b', { type: 'reasoning_delta', messageId: 'a2', text: 'thinking' }),
    rec('run-b', { type: 'tool_call', toolCallId: 't1', name: 'read_file', arguments: { path: 'a' } }),
    rec('run-b', { type: 'assistant_message', messageId: 'a2', text: 'a bad answer' }),
    rec('run-b', { type: 'turn_ended', status: 'failed' }),
    rec('restore-1', { type: 'checkpoint_restore_finished', restoreId: 'restore-1', checkpointId: 'c', status: 'completed', files: [], message: 'Files were put back.' }),
    rec('withdrawal-1', { type: 'turn_withdrawn', messageId: 'm2', withdrawnRunId: 'run-b', reason: 'regenerate' }),
    rec('run-c', { type: 'turn_started', messageId: 'm3', content: 'second' }),
    rec('run-c', { type: 'assistant_message', messageId: 'a3', text: 'a better answer' }),
    rec('run-c', { type: 'turn_ended', status: 'completed' }),
  ];
}

const ids = (rows: LoadedMessageDto[]) => rows.map(row => row.uuid).filter(uuid => !uuid?.startsWith('native-journal:'));
const EXPECTED = ['m1', 'a1', 'native-rules', 'native-restore:restore-1', 'native-withdrawn:run-b', 'm3', 'a3'];

describe('a withdrawn turn in the transcript', () => {
  it('leaves its rows out of history and keeps one quiet line, the shared rows and the journal', () => {
    const rows = projectNativeHistory(journal());
    expect(ids(rows)).toEqual(EXPECTED);
    const line = rows.find(row => row.uuid === 'native-withdrawn:run-b');
    expect(line?.message?.content).toBe(i18n.t('native.replyWithdrawn', { ns: 'chat' }));
    // The records of the withdrawn run stay in the journal row, for the technical details.
    const originals = rows.find(row => row.uuid === 'native-journal:session')?.nativeEvents ?? [];
    expect(originals.filter(frame => frame.runId === 'run-b')).toHaveLength(6);
  });

  it('gives the same rows when the records arrive one by one as the chat runs', () => {
    let rows: LoadedMessageDto[] = [];
    for (const frame of journal()) rows = projectNativeEvent(rows, frame);
    expect(ids(rows)).toEqual(EXPECTED);
  });

  it('removes the optimistic bubble of the new send when its turn starts', () => {
    const records = journal();
    const before = projectNativeHistory(records.slice(0, 11));
    expect(ids(before)).toContain('native-withdrawn:run-b');
    let rows: LoadedMessageDto[] = [...before, {
      type: LoadedMessageType.User, uuid: 'msg-local', message: { role: MessageRole.User, content: 'second' },
    }];
    for (const frame of records.slice(11)) rows = projectNativeEvent(rows, frame);
    expect(ids(rows)).toEqual(EXPECTED);
  });

  it('is the same when the older page is prepended after the withdrawal', () => {
    const records = journal();
    const newer = projectNativeHistory(records.slice(3));
    const rows = prependNativeHistory(newer, 'session', records.slice(0, 3));
    expect(ids(rows)).toEqual(EXPECTED);
  });
});

describe('the rows a withdrawn turn wrote beside its own', () => {
  const plan = (step: string) => ({ type: 'plan_updated', steps: [{ step, status: 'in_progress' }] }) as EngineEvent;
  const records = (): EngineEventEnvelope[] => {
    counter = 0;
    return [
      rec('run-a', { type: 'turn_started', messageId: 'm1', content: 'first' }),
      rec('run-a', plan('kept step')),
      rec('run-a', { type: 'turn_ended', status: 'completed' }),
      rec('run-b', { type: 'turn_started', messageId: 'm2', content: 'second' }),
      rec('run-b', { type: 'project_rules_notice', files: [] } as unknown as EngineEvent),
      rec('run-b', { type: 'hook_run', decision: 'block', reason: 'no' } as unknown as EngineEvent),
      rec('run-b', plan('withdrawn step')),
      rec('run-b', { type: 'turn_ended', status: 'completed' }),
      rec('withdrawal-1', { type: 'turn_withdrawn', messageId: 'm2', withdrawnRunId: 'run-b', reason: 'edit' }),
    ];
  };

  it('takes its hook and rules notices away with it', () => {
    const rows = projectNativeHistory(records());
    expect(rows.some(row => row.uuid?.startsWith('native-hook:') || row.uuid?.startsWith('native-rules:'))).toBe(false);
  });

  it('shows the plan of the last turn that still counts, in history and live', () => {
    const history = projectNativeHistory(records());
    expect(history.find(row => row.uuid === 'native-plan')?.nativePlan?.steps[0].step).toBe('kept step');
    let live: LoadedMessageDto[] = [];
    for (const frame of records()) live = projectNativeEvent(live, frame);
    expect(live.find(row => row.uuid === 'native-plan')?.nativePlan?.steps[0].step).toBe('kept step');
  });

  it('drops the plan row when no earlier turn wrote one', () => {
    const only = records().filter(frame => frame.runId !== 'run-a' || frame.event.type !== 'plan_updated');
    expect(projectNativeHistory(only).some(row => row.uuid === 'native-plan')).toBe(false);
  });
});

describe('a turn stopped before any reply', () => {
  it('leaves the transcript without a line in its place: its message went back to the composer', () => {
    counter = 0;
    const records = [
      rec('run-a', { type: 'turn_started', messageId: 'm1', content: 'first' }),
      rec('run-a', { type: 'assistant_message', messageId: 'a1', text: 'first answer' }),
      rec('run-a', { type: 'turn_ended', status: 'completed' }),
      rec('run-b', { type: 'turn_started', messageId: 'm2', content: 'stopped too soon' }),
      rec('run-b', { type: 'turn_ended', status: 'cancelled' }),
      rec('withdrawal-1', { type: 'turn_withdrawn', messageId: 'm2', withdrawnRunId: 'run-b', reason: 'stopped' }),
    ];
    expect(ids(projectNativeHistory(records))).toEqual(['m1', 'a1']);
    let rows: LoadedMessageDto[] = [];
    for (const frame of records) rows = projectNativeEvent(rows, frame);
    expect(ids(rows)).toEqual(['m1', 'a1']);
  });
});
