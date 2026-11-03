import { describe, expect, it } from 'vitest';
import { appendLiveOutput, terminalText } from '../liveOutput';

describe('live command output', () => {
  it('appends frames in the order they came', () => {
    expect(appendLiveOutput(appendLiveOutput(undefined, 'one', null), 'two', null)).toBe('onetwo');
  });

  it('says where bytes were left out, on a line of its own', () => {
    expect(appendLiveOutput('start', 'end', '[gap]')).toBe('start\n[gap]\nend');
    expect(appendLiveOutput('start\n', 'end', '[gap]')).toBe('start\n[gap]\nend');
    expect(appendLiveOutput(undefined, 'end', '[gap]')).toBe('[gap]\nend');
  });

  it('keeps the end when it grows past the limit, from a whole line when one is near', () => {
    const lines = Array.from({ length: 50 }, (_, index) => `line ${index}`).join('\n');
    const kept = appendLiveOutput(lines, '\nlast', null, 100);
    expect(kept.length).toBeLessThanOrEqual(100);
    expect(kept.endsWith('\nlast')).toBe(true);
    expect(lines.split('\n')).toContain(kept.split('\n')[0]);
  });

  it('does not start on half a character when no line starts near', () => {
    const kept = appendLiveOutput('😀'.repeat(2000), '', null, 101);
    expect(kept.charCodeAt(0) & 0xfc00).not.toBe(0xdc00);
    expect(kept.length).toBeLessThanOrEqual(101);
  });
});

describe('terminal text', () => {
  it('removes colours, cursor moves and titles, and leaves ordinary text alone', () => {
    expect(terminalText('\x1b[31mred\x1b[0m plain')).toBe('red plain');
    expect(terminalText('\x1b[2K\x1b[1Gline')).toBe('line');
    expect(terminalText('\x1b]0;title\x07after')).toBe('after');
    expect(terminalText('\x1b]8;;https://x\x1b\\link\x1b]8;;\x1b\\')).toBe('link');
    expect(terminalText('\x1b(Bdone')).toBe('done');
    expect(terminalText('a [31m b')).toBe('a [31m b');
    expect(terminalText('cut off \x1b[3')).toBe('cut off ');
  });

  it('leaves what a terminal leaves of a line a progress bar overwrote', () => {
    expect(terminalText('10%\r50%\r100%\ndone\r\n')).toBe('100%\ndone\n');
    expect(terminalText('one\r')).toBe('one');
  });
});
