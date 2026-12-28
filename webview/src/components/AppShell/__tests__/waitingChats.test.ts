import { describe, expect, it } from 'vitest';
import type { RunningSession } from '../useRunningSessions';
import { nextWaiting, waitingChats } from '../waitingChats';

const running = new Map<string, RunningSession>([
  ['late', { status: 'waiting', workingDir: '/a', createdAt: 30 }],
  ['busy', { status: 'running', workingDir: '/a', createdAt: 1 }],
  ['early', { status: 'waiting', workingDir: '/b', createdAt: 10 }],
]);

describe('the chats that wait for the user', () => {
  it('stand in the order their work began, without the ones that only run', () => {
    expect(waitingChats(running)).toEqual(['early', 'late']);
  });

  it('are gone round one after another from the chat on screen', () => {
    expect(nextWaiting(running, null)).toBe('early');
    expect(nextWaiting(running, 'busy')).toBe('early');
    expect(nextWaiting(running, 'early')).toBe('late');
    expect(nextWaiting(running, 'late')).toBe('early');
  });

  it('lead nowhere when none waits, or only the one on screen', () => {
    expect(nextWaiting(new Map(), 'busy')).toBeNull();
    expect(nextWaiting(new Map([['late', running.get('late')!]]), 'late')).toBeNull();
  });
});
