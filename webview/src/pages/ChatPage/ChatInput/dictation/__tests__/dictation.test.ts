import { describe, expect, it } from 'vitest';
import type { NativeProviderProfile } from '@/shared';
import { encodeWav, toBase64 } from '../wav';
import { spliceDictated } from '../spliceDictated';
import { createSilenceWatch, SILENCE_MS } from '../silence';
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

describe('createSilenceWatch', () => {
  it('ends only after quiet that follows speech', () => {
    const quiet = createSilenceWatch();
    expect(quiet(0.01, 0)).toBe(false);
    expect(quiet(0.01, 10_000)).toBe(false);
    expect(quiet(0.5, 10_100)).toBe(false);
    expect(quiet(0.02, 10_200)).toBe(false);
    expect(quiet(0.02, 10_200 + SILENCE_MS - 1)).toBe(false);
    expect(quiet(0.02, 10_200 + SILENCE_MS)).toBe(true);
  });

  it('starts the quiet stretch again when the speaker goes on', () => {
    const quiet = createSilenceWatch(1000);
    quiet(0.5, 0);
    quiet(0.01, 100);
    expect(quiet(0.1, 900)).toBe(false);
    expect(quiet(0.01, 1000)).toBe(false);
    expect(quiet(0.01, 1999)).toBe(false);
    expect(quiet(0.01, 2000)).toBe(true);
  });
});
