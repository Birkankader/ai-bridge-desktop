import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AGAIN, MINE_EVERY, openRoamLink, QUIET_EVERY, type RoamLinkOptions } from '../roamLink';
import type { RoamPose } from '../room/roam';

const ME: RoamPose = { x: 1, z: 2, heading: 0 };

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

/** A link on a server that answers with `answer`; what was asked, and the hands on it. */
function open(answer: () => unknown, options: Partial<RoamLinkOptions> = {}) {
  const asked: Record<string, unknown>[] = [];
  const state = { pose: null as RoamPose | null };
  const onRoamers = vi.fn();
  const onTaken = vi.fn();
  const link = openRoamLink({
    send: (async (_type: string, payload: Record<string, unknown>) => {
      asked.push(payload);
      return answer();
    }) as RoamLinkOptions['send'],
    tab: 'tab-1',
    pose: () => state.pose,
    pace: () => (state.pose ? 'mine' : 'quiet'),
    onRoamers,
    onTaken,
    ...options,
  });
  return { link, asked, state, onRoamers, onTaken };
}

describe('the link of who walks about', () => {
  it('asks once, and nothing more while nobody walks', async () => {
    const { asked } = open(() => ({ roamers: [], now: 5 }));
    await vi.advanceTimersByTimeAsync(QUIET_EVERY * 20);
    expect(asked).toEqual([{ tab: 'tab-1' }]);
  });

  it('says where the user is as they walk, that it began and that it is over', async () => {
    const mine = { id: 'me', x: 1, z: 2, heading: 0, at: 9 };
    const { link, asked, state, onRoamers } = open(() => ({ roamers: state.pose ? [mine] : [], now: 9 }));
    await vi.advanceTimersByTimeAsync(QUIET_EVERY);
    state.pose = ME;
    link.wake();
    await vi.advanceTimersByTimeAsync(MINE_EVERY * 3 + 5);
    expect(asked[1]).toEqual({ tab: 'tab-1', pose: ME, start: true });
    expect(asked[2]).toEqual({ tab: 'tab-1', pose: ME });
    expect(asked.length).toBeGreaterThanOrEqual(4);
    expect(onRoamers).toHaveBeenLastCalledWith([expect.objectContaining({ id: 'me' })], 9, ME);
    state.pose = null;
    link.wake();
    await vi.advanceTimersByTimeAsync(MINE_EVERY);
    const count = asked.length;
    expect(asked[count - 1]).toEqual({ tab: 'tab-1', end: true });
    await vi.advanceTimersByTimeAsync(QUIET_EVERY * 10);
    expect(asked).toHaveLength(count);
  });

  it('ends the walk when the page goes', async () => {
    const { link, asked, state } = open(() => ({ roamers: [] }));
    state.pose = ME;
    link.wake();
    await vi.advanceTimersByTimeAsync(MINE_EVERY * 2);
    link.close();
    expect(asked[asked.length - 1]).toEqual({ tab: 'tab-1', end: true });
    const count = asked.length;
    await vi.advanceTimersByTimeAsync(AGAIN * 3);
    expect(asked).toHaveLength(count);
  });

  it('lets another window of the user walk instead', async () => {
    const { link, state, onTaken } = open(() => ({ roamers: [], taken: state.pose !== null }));
    state.pose = ME;
    link.wake();
    await vi.advanceTimersByTimeAsync(10);
    expect(onTaken).toHaveBeenCalled();
    link.close();
  });

  it('tells the walk again from the start after the office was not reached', async () => {
    let down = true;
    const { link, asked, state } = open(() => {
      if (down) throw new Error('unreachable');
      return { roamers: [] };
    });
    state.pose = ME;
    link.wake();
    await vi.advanceTimersByTimeAsync(10);
    down = false;
    await vi.advanceTimersByTimeAsync(AGAIN + MINE_EVERY);
    expect(asked[asked.length - 2]).toMatchObject({ start: true });
    link.close();
  });
});
