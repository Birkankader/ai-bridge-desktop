import { describe, expect, it } from 'vitest';
import { VoiceCutter } from '../voiceCutter';

const RATE = 16_000;
const CHUNK = 512;

/** [ms] of sound at one loudness, a chunk at a time. */
function play(cutter: VoiceCutter, ms: number, level: number) {
  for (let at = 0; at < ms; at += (CHUNK / RATE) * 1000) {
    cutter.push(Float32Array.from({ length: CHUNK }, (_, i) => (i % 2 ? level : -level)));
  }
}

function rig() {
  const heard: string[] = [];
  const lengths: number[] = [];
  const cutter = new VoiceCutter(RATE, {
    onBegin: () => heard.push('begin'),
    onPause: samples => { heard.push('pause'); lengths.push(samples.length / RATE); },
    onResume: () => heard.push('resume'),
    onEnd: samples => { heard.push(samples ? 'end' : 'noise'); if (samples) lengths.push(samples.length / RATE); },
  });
  play(cutter, 1_000, 0.002);
  return { cutter, heard, lengths };
}

describe('VoiceCutter', () => {
  it('tells the short pause first and the long one after it, with the start of the word kept', () => {
    const { cutter, heard, lengths } = rig();
    play(cutter, 800, 0.1);
    play(cutter, 400, 0.002);
    expect(heard).toEqual(['begin', 'pause']);
    expect(lengths[0]).toBeGreaterThan(1.2);
    play(cutter, 600, 0.002);
    expect(heard).toEqual(['begin', 'pause', 'end']);
  });

  it('goes on after a short pause as one utterance', () => {
    const { cutter, heard, lengths } = rig();
    play(cutter, 500, 0.1);
    play(cutter, 400, 0.002);
    play(cutter, 500, 0.1);
    play(cutter, 1_000, 0.002);
    expect(heard).toEqual(['begin', 'pause', 'resume', 'pause', 'end']);
    expect(lengths[2]).toBeGreaterThan(1.9);
  });

  it('takes a key press for a noise and a steady hum for quiet', () => {
    const { cutter, heard } = rig();
    play(cutter, 60, 0.2);
    play(cutter, 1_000, 0.002);
    expect(heard).toEqual(['begin', 'noise']);
    const loudRoom = rig();
    play(loudRoom.cutter, 20_000, 0.012);
    loudRoom.heard.length = 0;
    play(loudRoom.cutter, 3_000, 0.012);
    expect(loudRoom.heard).toEqual([]);
    play(loudRoom.cutter, 500, 0.12);
    expect(loudRoom.heard).toEqual(['begin']);
  });

  it('listens for as long as the key is held, and gives the words when it is let go', () => {
    const { cutter, heard } = rig();
    cutter.hold();
    play(cutter, 300, 0.1);
    play(cutter, 1_500, 0.002);
    play(cutter, 300, 0.1);
    expect(heard).toEqual(['begin']);
    cutter.release();
    expect(heard).toEqual(['begin', 'end']);
  });

  it('gives the sound as it comes, from before the first word', () => {
    let streamed = 0;
    let whole = 0;
    const cutter = new VoiceCutter(RATE, {
      onSound: samples => { streamed += samples.length; },
      onEnd: samples => { whole = samples?.length ?? 0; },
    });
    play(cutter, 1_000, 0.002);
    expect(streamed).toBe(0);
    play(cutter, 500, 0.1);
    play(cutter, 1_200, 0.002);
    expect(whole).toBeGreaterThan(0);
    expect(streamed).toBe(whole);
  });

  it('takes only a clearly louder voice while the app speaks', () => {
    const { cutter, heard } = rig();
    cutter.guard(true);
    play(cutter, 600, 0.012);
    // A click is loud but short.
    play(cutter, 60, 0.1);
    play(cutter, 300, 0.002);
    expect(heard).toEqual([]);
    // "Stop": two short sounds with a gap between them.
    play(cutter, 60, 0.1);
    play(cutter, 30, 0.004);
    play(cutter, 90, 0.1);
    expect(heard).toEqual(['begin']);
  });
});
