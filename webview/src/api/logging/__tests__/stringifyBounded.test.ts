import { describe, it, expect } from 'vitest';
import { stringifyBounded } from '../stringifyBounded';

const LIMIT = 1024 * 1024;

describe('stringifyBounded', () => {
  it('matches JSON.stringify under the limit', () => {
    const samples: unknown[] = [
      null, true, false, 0, -0, 1.5, 1e21, NaN, Infinity, 'text', 'quote " and \\ and \n and  ',
      [], {}, [1, 'a', null, undefined, () => 1, Symbol('s'), [2, [3]]],
      { a: 1, b: undefined, c: () => 1, d: Symbol('s'), e: { f: [true, { g: null }] } },
      { b: undefined, a: 1 },
      { 2: 'two', 1: 'one', z: 'z', a: 'a' },
      new Date(0), { when: new Date(1_700_000_000_000) },
      { toJSON: (key: string) => `custom ${key}` }, [{ toJSON: (key: string) => `at ${key}` }],
      new Number(3), new String('boxed'), new Boolean(false),
      new Map([['k', 1]]), new Set([1]), new Error('boom'),
      Object.assign([1, 2], { extra: 'ignored' }),
      // eslint-disable-next-line no-sparse-arrays
      [1, , 3],
      { type: 'assistant', uuid: 'u-1', message: { content: [{ type: 'text', text: 'hi' }] } },
    ];
    for (const sample of samples) {
      expect(stringifyBounded(sample, LIMIT)).toBe(JSON.stringify(sample));
    }
  });

  it('returns undefined for values JSON leaves out', () => {
    expect(stringifyBounded(undefined, LIMIT)).toBeUndefined();
    expect(stringifyBounded(() => 1, LIMIT)).toBeUndefined();
    expect(stringifyBounded(Symbol('s'), LIMIT)).toBeUndefined();
  });

  it('throws where JSON.stringify throws', () => {
    const cyclic: Record<string, unknown> = { a: 1 };
    cyclic.self = cyclic;
    expect(() => stringifyBounded(cyclic, LIMIT)).toThrow(TypeError);
    expect(() => stringifyBounded({ n: BigInt(1) }, LIMIT)).toThrow(TypeError);
  });

  it('allows the same object twice when it is not its own ancestor', () => {
    const shared = { x: 1 };
    const value = { a: shared, b: [shared, shared] };
    expect(stringifyBounded(value, LIMIT)).toBe(JSON.stringify(value));
  });

  it('cuts at the limit and says so', () => {
    const value = Array.from({ length: 1000 }, (_, i) => ({ index: i, text: 'x'.repeat(50) }));
    const full = JSON.stringify(value);
    const cut = stringifyBounded(value, 1000)!;
    expect(cut.startsWith(full.slice(0, 1000))).toBe(true);
    expect(cut).toBe(`${full.slice(0, 1000)}…[truncated: over 1000 characters]`);
  });

  it('keeps output that is exactly at the limit whole', () => {
    const value = { text: 'abc' };
    const full = JSON.stringify(value);
    expect(stringifyBounded(value, full.length)).toBe(full);
    expect(stringifyBounded(value, full.length - 1)).toBe(`${full.slice(0, -1)}…[truncated: over ${full.length - 1} characters]`);
  });

  it('cuts a huge string without quoting all of it', () => {
    const huge = 'y'.repeat(20 * 1024 * 1024);
    const cut = stringifyBounded({ huge }, 100)!;
    expect(cut).toBe(`${JSON.stringify({ huge }).slice(0, 100)}…[truncated: over 100 characters]`);
  });

  it('stops early on a whole transcript instead of serializing all of it', () => {
    // About 40 MB of JSON: what clicking a message logs in a long session.
    const transcript = Array.from({ length: 20_000 }, (_, i) => ({
      type: 'assistant',
      uuid: `uuid-${i}`,
      message: { content: [{ type: 'text', text: 'z'.repeat(2000) }] },
    }));
    const started = performance.now();
    const cut = stringifyBounded(transcript, 256 * 1024)!;
    const elapsed = performance.now() - started;
    expect(cut.length).toBeLessThan(256 * 1024 + 100);
    expect(cut.endsWith('…[truncated: over 262144 characters]')).toBe(true);
    // Generous bound for slow CI; the full JSON.stringify takes far longer.
    expect(elapsed).toBeLessThan(250);
  });
});
