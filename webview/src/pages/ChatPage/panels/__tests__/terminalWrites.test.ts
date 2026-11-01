import { describe, expect, it } from 'vitest';
import { createTerminalWrites } from '../terminalWrites';

/** Let the queue's awaits and the microtask chain run. */
const tick = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

describe('terminal keystroke order', () => {
  it('sends several quick inputs in the order typed, one batch in flight', async () => {
    const sent: string[] = [];
    const releases: Array<() => void> = [];
    const writes = createTerminalWrites((_id, data) => {
      sent.push(data);
      return new Promise<void>((resolve) => releases.push(resolve));
    });
    writes.push('t1', 'e');
    writes.push('t1', 'c');
    writes.push('t1', 'h');
    await tick();
    // Only the first batch is in flight: the other two cannot overtake it.
    expect(sent).toEqual(['e']);
    releases.shift()?.();
    await tick();
    // What was typed meanwhile went as one message, after the first.
    expect(sent).toEqual(['e', 'ch']);
    releases.shift()?.();
    await tick();
    expect(sent.join('')).toBe('ech');
    expect(releases).toHaveLength(0);
  });

  it('never lets a blocked terminal hold up another one', async () => {
    const sent: Array<[string, string]> = [];
    const writes = createTerminalWrites((terminalId, data) => {
      sent.push([terminalId, data]);
      return terminalId === 'blocked' ? new Promise<void>(() => undefined) : Promise.resolve();
    });
    writes.push('blocked', 'a');
    writes.push('free', 'b');
    await tick();
    expect(sent).toEqual([
      ['blocked', 'a'],
      ['free', 'b'],
    ]);
  });

  it('keeps going after a refused write', async () => {
    const sent: string[] = [];
    let refuse = true;
    const writes = createTerminalWrites(async (_id, data) => {
      sent.push(data);
      if (refuse) {
        refuse = false;
        throw new Error('the write was refused');
      }
    });
    writes.push('t1', 'a');
    writes.push('t1', 'b');
    await tick();
    writes.push('t1', 'c');
    await tick();
    expect(sent).toEqual(['a', 'b', 'c']);
  });

  it('drops what a closed terminal had queued', async () => {
    const sent: string[] = [];
    const writes = createTerminalWrites((_id, data) => {
      sent.push(data);
      return new Promise<void>(() => undefined);
    });
    writes.push('t1', 'a');
    writes.push('t1', 'b');
    writes.forget('t1');
    await tick();
    expect(sent).toEqual(['a']);
  });
});
