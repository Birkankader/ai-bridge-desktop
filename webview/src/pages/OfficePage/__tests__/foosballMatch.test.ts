import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FOOSBALL_ITEM, invitationFor, inviteBlock, matchAt, readFoosball, sideOf, type FoosballMatch } from '../foosball/foosball';
import { openLink, WATCH_EVERY, type Send } from '../foosball/link';
import { MatchRunner, SILENT_MS, type RunnerState } from '../foosball/runner';
import { WIN } from '../foosball/sim';
import type { OfficePerson, OfficeView } from '../officeTypes';

const MATCH: FoosballMatch = {
  id: 7, table: 3, by: 'ayse', to: 'can', stage: 'playing', since: 1000, score: [0, 0], end: null, winner: null,
};
const view = (foosball: unknown) => ({ foosball }) as OfficeView;
const last = (states: RunnerState[]): RunnerState | undefined => states[states.length - 1];

describe('the foosball of the office view', () => {
  it('reads what the server sent and leaves out what it cannot read', () => {
    const read = readFoosball(view({
      coinPrice: 500, coins: 2, keeper: 'can', share: 25,
      matches: [MATCH, { id: 'x' }, { ...MATCH, id: 8, to: undefined, end: undefined, winner: undefined }, { ...MATCH, stage: 'dreaming' }],
      wins: [{ id: 'can', wins: 3 }, { id: 4 }, null],
    }));
    expect(read?.matches).toEqual([MATCH, { ...MATCH, id: 8, to: null }]);
    expect(read?.wins).toEqual([{ id: 'can', wins: 3 }]);
    expect(read?.keeper).toBe('can');
    expect(readFoosball(view({ coinPrice: 500, coins: 0, keeper: 'can', share: 0 }))?.keeper).toBeNull();
    for (const none of [null, undefined, 'x', {}, { coinPrice: -1, coins: 0 }]) expect(readFoosball(view(none))).toBeNull();
    expect(FOOSBALL_ITEM).toBe('fun.foosball');
  });

  it('knows whose match and whose invitation it is', () => {
    const call: FoosballMatch = { ...MATCH, id: 9, table: 4, by: 'ece', to: 'deniz', stage: 'invited' };
    const foosball = readFoosball(view({ coinPrice: 1, coins: 1, matches: [MATCH, call] }))!;
    expect([sideOf(MATCH, 'ayse'), sideOf(MATCH, 'can'), sideOf(MATCH, 'ece'), sideOf(MATCH, null)]).toEqual([0, 1, null, null]);
    expect(sideOf({ ...MATCH, to: null }, null)).toBeNull();
    expect(matchAt(foosball, 3)?.id).toBe(7);
    expect(matchAt(foosball, 5)).toBeNull();
    expect(invitationFor(foosball, 'deniz')?.id).toBe(9);
    expect(invitationFor(foosball, 'ece')).toBeNull();
    expect(invitationFor(foosball, 'can')).toBeNull();
    const person = (id: string, state = 'idle') => ({ id, name: id, state }) as OfficePerson;
    expect(inviteBlock(foosball, person('can'))).toBe('plays');
    expect(inviteBlock(foosball, person('ali', 'offline'))).toBe('notHere');
    expect(inviteBlock(foosball, person('ali'))).toBeNull();
  });
});

/** An office server that carries one match: the newest frame of each side to the other. */
function fakeServer(match: FoosballMatch) {
  const frames: Record<'host' | 'guest', { seq: number; frame?: number[] }> = { host: { seq: 0 }, guest: { seq: 0 } };
  const state = { match: { ...match }, down: false };
  const sendAs = (who: 'host' | 'guest' | 'watcher'): Send => (async (_type: string, payload: Record<string, unknown> = {}) => {
    if (state.down) throw new Error('down');
    if (who !== 'watcher' && Array.isArray(payload.frame) && state.match.stage === 'playing') {
      frames[who] = { seq: frames[who].seq + 1, frame: [...payload.frame as number[]] };
      if (who === 'host') {
        state.match.score = [...payload.score as [number, number]];
        if (payload.over) {
          const [a, b] = state.match.score;
          Object.assign(state.match, { stage: 'over', end: 'played', winner: a > b ? match.by : match.to });
        }
      }
    }
    const theirs = who === 'host' ? frames.guest : frames.host;
    return { match: { ...state.match, score: [...state.match.score] }, seq: theirs.seq, ...(theirs.seq !== payload.after && theirs.frame ? { frame: theirs.frame } : {}) };
  }) as Send;
  return { state, frames, sendAs };
}

describe('a match between two computers', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  /** Both windows drawn sixty times a second for `seconds`. */
  async function play(runners: MatchRunner[], seconds: number, each?: () => void): Promise<void> {
    for (let t = 0; t < seconds; t += 1 / 60) {
      for (const runner of runners) runner.tick(1 / 60);
      each?.();
      await vi.advanceTimersByTimeAsync(1000 / 60);
    }
  }

  function pair() {
    const server = fakeServer(MATCH);
    const states: Record<'host' | 'guest', RunnerState[]> = { host: [], guest: [] };
    const make = (who: 'host' | 'guest') => new MatchRunner({
      match: MATCH, side: who === 'host' ? 0 : 1, level: null, send: server.sendAs(who), onState: state => states[who].push(state), random: () => 0.4,
    });
    return { server, states, make };
  }

  it('stands until both are there, then both see the same game', async () => {
    const { server, states, make } = pair();
    const host = make('host');
    await play([host], 2);
    expect(host.game.time).toBe(0);
    const guest = make('guest');
    guest.slide(0.5);
    await play([host, guest], 4);
    expect(last(states.host)?.waiting).toBe(false);
    expect(last(states.guest)?.waiting).toBe(false);
    expect(host.game.time).toBeGreaterThan(3);
    expect(Math.abs(guest.game.time - host.game.time)).toBeLessThan(0.2);
    // The guest's hand reached the host's table.
    host.rodsOf(1).forEach((rod, i) => expect(rod.z).toBeCloseTo(guest.rodsOf(1)[i].z, 2));
    expect(server.frames.guest.seq).toBeGreaterThan(50);
    host.stop();
    guest.stop();
  });

  it('waits for a side that falls silent, and goes on when it is heard again', async () => {
    const { server, make } = pair();
    const [host, guest] = [make('host'), make('guest')];
    await play([host, guest], 2);
    server.state.down = true;
    await play([host, guest], SILENT_MS / 1000 + 0.5);
    const stood = host.game.time;
    await play([host, guest], 1);
    expect(host.game.time).toBe(stood);
    server.state.down = false;
    await play([host, guest], 2);
    expect(host.game.time).toBeGreaterThan(stood + 1);
    host.stop();
    guest.stop();
  });

  it('both learn the end and the winner from the last goal', async () => {
    const { server, states, make } = pair();
    const [host, guest] = [make('host'), make('guest')];
    await play([host, guest], 3);
    host.game.score = [1, WIN - 1];
    host.game.phase = 'play';
    host.game.ball = { x: -0.585, z: 0, vx: -2, vz: 0 };
    await play([host, guest], 3);
    for (const who of ['host', 'guest'] as const) {
      expect(last(states[who])).toMatchObject({ end: 'played', winner: 1, score: [1, WIN] });
    }
    expect(server.state.match).toMatchObject({ stage: 'over', winner: 'can' });
    host.stop();
    guest.stop();
  });

  it('a colleague who leaves ends it for the other', async () => {
    const { server, states, make } = pair();
    const [host, guest] = [make('host'), make('guest')];
    await play([host, guest], 2);
    guest.stop();
    Object.assign(server.state.match, { stage: 'over', end: 'left', winner: 'ayse' });
    await play([host], 0.5);
    expect(last(states.host)).toMatchObject({ end: 'left', winner: 0 });
    host.stop();
  });

  it('against the computer it plays at once, tells the office, and stands while paused', async () => {
    const solo = { ...MATCH, to: null, score: [2, 1] as [number, number] };
    const server = fakeServer(solo);
    const runner = new MatchRunner({ match: solo, side: 0, level: 'normal', send: server.sendAs('host'), onState: () => undefined, random: () => 0.4 });
    // A page loaded again goes on with the score the office has.
    expect(runner.game.score).toEqual([2, 1]);
    await play([runner], 3);
    expect(runner.game.time).toBeGreaterThan(2.5);
    expect(server.frames.host.seq).toBeGreaterThan(40);
    runner.paused = true;
    const stood = runner.game.time;
    const said = server.frames.host.seq;
    await play([runner], 1);
    expect(runner.game.time).toBe(stood);
    // The office still hears from it, or it would end the match.
    expect(server.frames.host.seq).toBeGreaterThan(said);
    runner.stop();
  });

  it('a watcher gets the frames and says none, until the match is gone', async () => {
    const server = fakeServer(MATCH);
    server.frames.host = { seq: 3, frame: [1, 2, 3] };
    const seen: number[][] = [];
    const asked = vi.fn(server.sendAs('watcher')) as unknown as Send;
    const close = openLink({ send: asked, match: 7, every: WATCH_EVERY, onFrame: frame => seen.push(frame), onMatch: () => undefined, onGone: () => undefined });
    await vi.advanceTimersByTimeAsync(1000);
    expect(seen).toEqual([[1, 2, 3]]);
    const calls = vi.mocked(asked).mock.calls;
    expect(calls.length).toBeLessThanOrEqual(12);
    expect(calls.every(([, payload]) => payload?.frame === undefined)).toBe(true);
    close();
    const before = calls.length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.length).toBe(before);

    const gone = vi.fn();
    openLink({ send: (async () => ({ refused: 'unknownMatch' })) as Send, match: 7, every: 100, onFrame: () => undefined, onMatch: () => undefined, onGone: gone });
    await vi.advanceTimersByTimeAsync(1000);
    expect(gone).toHaveBeenCalledTimes(1);
  });
});
