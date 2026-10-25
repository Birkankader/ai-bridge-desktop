import { describe, expect, it } from 'vitest';
import { readApiRecoveryStatus, readTaskQueueSnapshot } from '../payloadGuards';

describe('readApiRecoveryStatus', () => {
  it('keeps every field of a well-formed status', () => {
    const status = readApiRecoveryStatus({
      phase: 'waiting', attempt: 2, retryAt: 5000, kind: 'network', maxAttempts: 8,
    });
    expect(status).toEqual({ phase: 'waiting', attempt: 2, retryAt: 5000, kind: 'network', maxAttempts: 8 });
  });

  it('drops fields that are present but not of the declared type', () => {
    expect(readApiRecoveryStatus({ phase: 'failed', attempt: 1, retryAt: 'soon', kind: 'weird' }))
      .toEqual({ phase: 'failed', attempt: 1, retryAt: undefined, kind: undefined, maxAttempts: undefined });
  });

  it('rejects a payload that is not a recovery status', () => {
    expect(readApiRecoveryStatus(undefined)).toBeNull();
    expect(readApiRecoveryStatus({})).toBeNull();
    // `idle` is the caller's "no status" case, not a status of its own.
    expect(readApiRecoveryStatus({ phase: 'idle', attempt: 0 })).toBeNull();
    expect(readApiRecoveryStatus({ phase: 'compacting' })).toBeNull();
    expect(readApiRecoveryStatus({ phase: 'unknown-phase', attempt: 1 })).toBeNull();
  });
});

describe('readTaskQueueSnapshot', () => {
  it('reads the task fields the queue handler uses', () => {
    const snapshot = readTaskQueueSnapshot({
      limit: 2,
      tasks: [
        { id: 'a', sessionId: 's', workingDir: '/w', state: 'queued', createdAt: 1, userMessageId: 'msg-1' },
        { id: 'b', sessionId: 's', workingDir: '/w', state: 'running', createdAt: 2, startedAt: 3 },
      ],
      changedTask: { id: 'b', sessionId: 's', workingDir: '/w', state: 'running', createdAt: 2, startedAt: 3 },
    });
    // Narrowing, not rewriting: every field the backend sent is still there.
    expect(snapshot?.tasks).toHaveLength(2);
    expect(snapshot?.tasks[0]).toMatchObject({ id: 'a', state: 'queued', userMessageId: 'msg-1' });
    expect(snapshot?.tasks[1]).toMatchObject({ id: 'b', state: 'running', startedAt: 3 });
    expect(snapshot?.changedTask).toMatchObject({ id: 'b', state: 'running', startedAt: 3 });
  });

  it('leaves changedTask out when the payload has none', () => {
    const snapshot = readTaskQueueSnapshot({ limit: 1, tasks: [{ state: 'queued' }] });
    expect(snapshot?.tasks).toEqual([{ state: 'queued' }]);
    expect(snapshot?.changedTask).toBeUndefined();
  });

  it('rejects the whole snapshot rather than a partly unreadable queue', () => {
    expect(readTaskQueueSnapshot(undefined)).toBeNull();
    expect(readTaskQueueSnapshot({ tasks: 'not-an-array' })).toBeNull();
    expect(readTaskQueueSnapshot({ tasks: [{ state: 'queued' }, { state: 'invented' }] })).toBeNull();
    expect(readTaskQueueSnapshot({ tasks: [{ state: 'queued' }, null] })).toBeNull();
    expect(readTaskQueueSnapshot({ tasks: [], changedTask: { state: 'invented' } })).toBeNull();
  });
});
