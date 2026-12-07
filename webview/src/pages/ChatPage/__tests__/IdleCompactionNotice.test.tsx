import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { IdleCompactionNotice, summaryWhileAway } from '../IdleCompactionNotice';

afterEach(cleanup);

const frame = (seq: number, event: EngineEvent, sessionId = 'chat'): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId, runId: 'run', seq,
  timestamp: '2026-12-07T00:00:00.000Z', event,
});
const committed = (seq: number, trigger: 'idle' | 'manual' | 'threshold') => frame(seq, {
  type: 'compaction_committed', compactionId: `c${seq}`, sourceHeadSeq: seq - 2, coveredThroughSeq: seq - 4,
  previousCompactionId: null, sourceContextSha256: 'x', summary: 'Goal: fix it', beforeContextJsonBytes: 9000,
  afterContextJsonBytes: 1000, compactedTurnCount: 4, retainedTurnCount: 2, trigger,
});
const sent = (seq: number, origin?: string) =>
  frame(seq, { type: 'turn_started', messageId: `m${seq}`, content: 'back', ...(origin ? { origin } : {}) });
const rows = (...events: EngineEventEnvelope[]) => [{ nativeEvents: events }];

describe('the summary made while the user was away', () => {
  it('is shown after the one message that brought the user back, and gone after the next', () => {
    expect(summaryWhileAway(rows(sent(1), committed(5, 'idle')))).toBeNull();
    expect(summaryWhileAway(rows(sent(1), committed(5, 'idle'), sent(6)))?.seq).toBe(5);
    expect(summaryWhileAway(rows(sent(1), committed(5, 'idle'), sent(6), sent(9)))).toBeNull();
  });

  it('counts only the user\'s own messages and only an idle summary', () => {
    expect(summaryWhileAway(rows(committed(5, 'idle'), sent(6, 'goal')))).toBeNull();
    expect(summaryWhileAway(rows(committed(5, 'idle'), sent(6, 'goal'), sent(8)))?.seq).toBe(5);
    expect(summaryWhileAway(rows(committed(5, 'manual'), sent(6)))).toBeNull();
    // A later summary of another kind replaces it.
    expect(summaryWhileAway(rows(committed(5, 'idle'), committed(7, 'threshold'), sent(8)))).toBeNull();
  });

  it('says what was summarized and closes', () => {
    render(<IdleCompactionNotice messages={rows(committed(5, 'idle'), sent(6))} />);
    const notice = screen.getByRole('status');
    expect(notice.textContent).toMatch(/4/);
    expect(notice.textContent).toMatch(/2/);
    fireEvent.click(screen.getByRole('button'));
    expect(screen.queryByRole('status')).toBeNull();
  });
});
