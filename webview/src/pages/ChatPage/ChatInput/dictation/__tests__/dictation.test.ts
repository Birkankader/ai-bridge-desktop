import { describe, expect, it } from 'vitest';
import type { NativeProviderProfile } from '@/shared';
import { encodeWav, toBase64 } from '../wav';
import { spliceDictated } from '../spliceDictated';
import { levelOf, MAX_PHRASE_MS, PAUSE_MS, PhraseCutter, resample } from '../phrases';
import { speechProfile } from '../useDictation';

describe('encodeWav', () => {
  it('writes a 16 kHz mono 16-bit PCM header and clamps the samples', () => {
    const bytes = encodeWav(new Float32Array([0, 1, -1, 2]), 16_000);
    const view = new DataView(bytes.buffer);
    const text = (at: number) => String.fromCharCode(...bytes.subarray(at, at + 4));
    expect(text(0)).toBe('RIFF');
    expect(text(8)).toBe('WAVE');
    expect(text(36)).toBe('data');
    expect(view.getUint16(22, true)).toBe(1);
    expect(view.getUint32(24, true)).toBe(16_000);
    expect(view.getUint16(34, true)).toBe(16);
    expect(view.getUint32(40, true)).toBe(8);
    expect(bytes.length).toBe(52);
    expect(view.getInt16(44, true)).toBe(0);
    expect(view.getInt16(46, true)).toBe(0x7fff);
    expect(view.getInt16(48, true)).toBe(-0x8000);
    expect(view.getInt16(50, true)).toBe(0x7fff);
  });

  it('encodes long recordings to base64 without overflowing', () => {
    const bytes = new Uint8Array(200_000).fill(65);
    expect(atob(toBase64(bytes)).length).toBe(200_000);
  });
});

describe('spliceDictated', () => {
  it('puts the words at the caret with a space where they would run into a word', () => {
    expect(spliceDictated('', 0, 'merhaba')).toEqual({ value: 'merhaba', caret: 7 });
    expect(spliceDictated('Hello', 5, 'world')).toEqual({ value: 'Hello world', caret: 11 });
    expect(spliceDictated('ab', 1, 'X')).toEqual({ value: 'a X b', caret: 3 });
    expect(spliceDictated('Hi .', 3, 'there')).toEqual({ value: 'Hi there.', caret: 8 });
    expect(spliceDictated('line\n', 5, 'next')).toEqual({ value: 'line\nnext', caret: 9 });
  });

  it('never reaches past the draft', () => {
    expect(spliceDictated('ab', 99, 'c').value).toBe('ab c');
  });
});

describe('speechProfile', () => {
  const profile = (id: string, transcriptionModel?: string) => ({ id, transcriptionModel }) as unknown as NativeProviderProfile;

  it('prefers the chat profile, then the active one, then any that names a model', () => {
    const profiles = [profile('a'), profile('b', 'whisper-large-v3'), profile('c', 'whisper-1')];
    expect(speechProfile(profiles, 'c', 'b')?.id).toBe('c');
    expect(speechProfile(profiles, 'a', 'b')?.id).toBe('b');
    expect(speechProfile(profiles, 'a', 'a')?.id).toBe('b');
  });

  it('finds none when no profile names a speech-to-text model', () => {
    expect(speechProfile([profile('a'), profile('b', '  ')], 'a', 'b')).toBeUndefined();
  });
});

describe('PhraseCutter', () => {
  const RATE = 16_000;
  /** A chunk of [ms] milliseconds at [value]. */
  const chunk = (ms: number, value: number) => new Float32Array((RATE * ms) / 1000).fill(value);
  const feed = (cutter: PhraseCutter, ms: number, value: number) => {
    const phrases: Float32Array[] = [];
    for (let left = ms; left > 0; left -= 100) {
      const part = chunk(Math.min(100, left), value);
      const phrase = cutter.push(part, levelOf(part));
      if (phrase) phrases.push(phrase);
    }
    return phrases;
  };

  it('sends nothing for quiet and cuts a phrase at a pause after speech', () => {
    const cutter = new PhraseCutter(RATE);
    expect(feed(cutter, 2000, 0.001)).toEqual([]);
    expect(feed(cutter, 1000, 0.4)).toEqual([]);
    const phrases = feed(cutter, PAUSE_MS, 0.001);
    expect(phrases).toHaveLength(1);
    // The speech, what came just before it, and the pause.
    const seconds = phrases[0].length / RATE;
    expect(seconds).toBeGreaterThanOrEqual(1 + PAUSE_MS / 1000);
    expect(seconds).toBeLessThanOrEqual(1.3 + PAUSE_MS / 1000 + 0.01);
    expect(cutter.flush()).toBeNull();
  });

  it('keeps listening after a phrase and cuts the next one too', () => {
    const cutter = new PhraseCutter(RATE);
    feed(cutter, 500, 0.4);
    expect(feed(cutter, PAUSE_MS, 0)).toHaveLength(1);
    feed(cutter, 500, 0.4);
    expect(feed(cutter, PAUSE_MS - 100, 0)).toEqual([]);
    // A short breath does not end the phrase.
    feed(cutter, 300, 0.4);
    expect(feed(cutter, PAUSE_MS, 0)).toHaveLength(1);
  });

  it('cuts a long phrase without a pause and hands over the rest when listening stops', () => {
    const cutter = new PhraseCutter(RATE);
    expect(feed(cutter, MAX_PHRASE_MS + 100, 0.4)).toHaveLength(1);
    feed(cutter, 400, 0.4);
    expect(cutter.flush()?.length).toBeGreaterThan(0);
    expect(cutter.flush()).toBeNull();
  });
});

describe('resample', () => {
  it('turns 48 kHz into 16 kHz and leaves 16 kHz alone', () => {
    const samples = new Float32Array(48_000).fill(0.5);
    expect(resample(samples, 48_000, 16_000)).toHaveLength(16_000);
    const same = new Float32Array(10);
    expect(resample(same, 16_000, 16_000)).toBe(same);
  });
});
