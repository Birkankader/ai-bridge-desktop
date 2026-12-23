import { describe, expect, it, vi } from 'vitest';
import { LiveVoice, pcm16, type VoiceAudio } from '../liveVoice';

const settle = () => new Promise(done => { setTimeout(done, 0); });

/** A core that answers only when it is told to. */
function core() {
  const got: VoiceAudio[] = [];
  const answers: ((taken: boolean) => void)[] = [];
  const send = vi.fn((audio: VoiceAudio) => {
    got.push(audio);
    return new Promise<{ taken: boolean }>(done => answers.push(taken => done({ taken })));
  });
  const answer = async (taken = true) => { answers.shift()?.(taken); await settle(); };
  return { got, send, answer };
}

describe('LiveVoice', () => {
  it('writes samples as 16-bit ones', () => {
    const bytes = atob(pcm16([new Float32Array([0, 1]), new Float32Array([-1, 2])]));
    expect([...bytes].map(letter => letter.charCodeAt(0))).toEqual([0, 0, 0xff, 0x7f, 0, 0x80, 0xff, 0x7f]);
  });

  it('sends one after another, and what was said meanwhile together', async () => {
    const { got, send, answer } = core();
    const live = new LiveVoice(send, vi.fn());
    live.begin();
    live.push(new Float32Array([0]));
    live.push(new Float32Array([0, 0]));
    live.push(new Float32Array([0]));
    const taken = live.end('hello', Date.now() - 500);
    expect(got.map(frame => frame.state)).toEqual(['begin']);
    await answer();
    expect(got[1]).toMatchObject({ state: 'more', audio: pcm16([new Float32Array(3)]) });
    await answer();
    expect(got[2]).toMatchObject({ state: 'end', text: 'hello' });
    expect(got[2].beganAgoMs).toBeGreaterThanOrEqual(500);
    await answer(false);
    expect(await taken).toBe(false);
  });

  it('does not send what was dropped before it went', async () => {
    const { got, send, answer } = core();
    const live = new LiveVoice(send, vi.fn());
    live.begin();
    live.push(new Float32Array(2));
    live.push(new Float32Array(2));
    live.drop();
    // The next speech begins while the drop still waits, and is dropped whole.
    live.begin();
    live.push(new Float32Array(2));
    live.drop();
    await answer();
    await answer();
    expect(got.map(frame => frame.state)).toEqual(['begin', 'drop']);
  });

  it('goes on after a send that failed', async () => {
    const problem = vi.fn();
    const send = vi.fn().mockRejectedValueOnce(new Error('closed')).mockResolvedValue({ taken: true });
    const live = new LiveVoice(send, problem);
    live.begin();
    live.push(new Float32Array(1));
    expect(await live.end(undefined, Date.now())).toBe(true);
    expect(problem).toHaveBeenCalledTimes(1);
    expect(send).toHaveBeenLastCalledWith({ state: 'end', beganAgoMs: expect.any(Number) as number });
  });
});
