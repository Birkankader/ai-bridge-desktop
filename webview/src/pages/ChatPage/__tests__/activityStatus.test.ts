import { describe, expect, it } from 'vitest';
import { resolveActivityStatus } from '../activityStatus';
const idle = { connected: true, permission: false, busy: false, streaming: false, backgroundCount: 0 };
describe('activity status priority', () => {
  it('never claims a disconnected task is stopped or running', () => {
    expect(resolveActivityStatus({ ...idle, connected: false, streaming: true, permission: true })).toBe('unknown');
  });
  it('prioritizes a user action over provider retry and streaming', () => {
    expect(resolveActivityStatus({ ...idle, permission: true, recoveryPhase: 'waiting', streaming: true })).toBe('permission');
  });
  it('distinguishes queue, sending, retry and response phases', () => {
    expect(resolveActivityStatus({ ...idle, taskState: 'queued', busy: true })).toBe('queued');
    expect(resolveActivityStatus({ ...idle, busy: true })).toBe('sending');
    expect(resolveActivityStatus({ ...idle, streaming: true })).toBe('streaming');
    expect(resolveActivityStatus({ ...idle, recoveryPhase: 'waiting', streaming: true })).toBe('retry');
  });
  it('keeps background work visible after the response ends', () => {
    expect(resolveActivityStatus({ ...idle, backgroundCount: 2 })).toBe('background');
    expect(resolveActivityStatus({ ...idle, recoveryPhase: 'failed' })).toBeNull();
  });
  it('labels parked and resuming native roots without reporting completion or an active response slot', () => {
    expect(resolveActivityStatus({ ...idle, taskState: 'waiting', streaming: true, busy: true })).toBe('waiting');
    expect(resolveActivityStatus({ ...idle, taskState: 'resuming', streaming: true, busy: true })).toBe('resuming');
  });
});
