import { describe, expect, it } from 'vitest';
import { formatTokens, roomPeople, stateCounts, type OfficeView } from '../officeTypes';

function view(change: Partial<OfficeView> = {}): OfficeView {
  return {
    enabled: true,
    url: 'http://office:7420',
    customUrl: null,
    builtInUrl: 'http://office:7420',
    informed: true,
    notice: null,
    me: { id: 'me', name: 'Me Myself', state: 'working' },
    status: { phase: 'connected', error: null, at: 0 },
    people: [],
    leaderboard: null,
    serverNow: null,
    every: 15,
    today: { date: '2026-12-08', input: 0, output: 0 },
    ...change,
  };
}

describe('roomPeople', () => {
  it('is nobody before the core answers', () => {
    expect(roomPeople(null)).toEqual([]);
  });

  it('seats the user alone while the server has not answered', () => {
    expect(roomPeople(view())).toEqual([{ id: 'me', name: 'Me Myself', state: 'working', you: true }]);
  });

  it("takes the user's own state from this app, and everyone else's from the server", () => {
    const people = roomPeople(view({
      me: { id: 'me', name: 'Me Myself', state: 'idle' },
      people: [
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
        { id: 'ayse', name: 'Ayşe', state: 'offline' },
      ],
    }));
    expect(people).toEqual([
      { id: 'me', name: 'Me Myself', state: 'idle', you: true },
      { id: 'ayse', name: 'Ayşe', state: 'offline' },
    ]);
  });

  it('draws an unknown state as asleep and leaves out entries without an id', () => {
    const people = roomPeople(view({
      people: [
        { id: 'x', name: 'X', state: 'dancing' as never },
        { id: '', name: 'Nobody', state: 'working' },
      ],
    }));
    expect(people.map(p => [p.id, p.state])).toEqual([['x', 'offline'], ['me', 'working']]);
  });

  it('shows the user around, not working, while the office is off', () => {
    expect(roomPeople(view({ enabled: false }))[0].state).toBe('idle');
  });
});

describe('stateCounts and formatTokens', () => {
  it('counts each state', () => {
    expect(stateCounts([
      { id: 'a', name: 'A', state: 'working' },
      { id: 'b', name: 'B', state: 'offline' },
      { id: 'c', name: 'C', state: 'offline' },
    ])).toEqual({ working: 1, idle: 0, offline: 2 });
  });

  it('says a token count as people say it', () => {
    expect(formatTokens(950, 'en')).toBe('950');
    expect(formatTokens(12_400, 'en')).toBe('12.4K');
    expect(formatTokens(3_100_000, 'en')).toBe('3.1M');
    expect(formatTokens(2_000_000_000, 'en')).toBe('2B');
  });
});
