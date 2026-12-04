import { describe, expect, it } from 'vitest';
import { projectNativeEvent } from '../nativeProjection';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { getTextContent } from '@/types';

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'session', runId: 'run', seq,
  timestamp: '2026-11-24T00:00:00.000Z', event,
});
const repeated = (names: string[]): EngineEvent => ({
  type: 'repeated_calls', names, times: 3, toolCallIds: ['a', 'b', 'c'], notice: 1,
});
const line = (event: EngineEvent) => {
  const row = projectNativeEvent([], frame(5, event)).find(message => message.uuid === 'native-repeated-calls:5');
  return row && getTextContent(row);
};

describe('the note that the agent keeps getting the same answers', () => {
  // The model is told; the user is not asked anything, so the chat stays quiet.
  it('adds no row to the chat', () => {
    expect(line(repeated(['read_file']))).toBeUndefined();
    expect(line(repeated(['edit_file', 'run_command']))).toBeUndefined();
  });

  it('adds no row for a record that names no call', () => {
    expect(line(repeated([]))).toBeUndefined();
  });
});
