import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';

const send = vi.fn();
const bridge = { send };
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('../microphones', () => ({
  openMicrophone: () => Promise.resolve({ getTracks: () => [], getAudioTracks: () => [] }),
}));

import { useVoice, type VoiceEvents } from '../useVoice';

const CHUNK = 512;
let hear: ((event: { inputBuffer: { getChannelData: () => Float32Array } }) => void) | null = null;

class FakeContext {
  sampleRate = 16_000;
  state = 'running';
  destination = {};
  createMediaStreamSource = () => ({ connect: vi.fn(), disconnect: vi.fn() });
  createGain = () => ({ gain: { value: 0 }, connect: vi.fn(), disconnect: vi.fn() });
  createScriptProcessor = () => ({
    connect: vi.fn(), disconnect: vi.fn(),
    set onaudioprocess(listener: typeof hear) { hear = listener; },
  });
  close = () => Promise.resolve();
}

/** [ms] of a voice, or of silence. */
function sound(ms: number, level: number) {
  act(() => {
    for (let at = 0; at < ms; at += (CHUNK / 16_000) * 1000) {
      hear?.({ inputBuffer: { getChannelData: () => Float32Array.from({ length: CHUNK }, (_, i) => level * Math.sin(i / 4)) } });
    }
  });
}

const audio = () => send.mock.calls.filter(call => call[0] === MessageType.SEND_VOICE_AUDIO).map(call => call[1] as { state: string; text?: string });
const events = (more: Partial<VoiceEvents> = {}): VoiceEvents => ({
  onBegin: vi.fn(), onOver: vi.fn(), onWords: vi.fn(), onProblem: vi.fn(), onClaps: () => false,
  toLive: () => true, needsWords: () => false, mayGoOn: () => true, isEcho: () => false, onLive: vi.fn(), ...more,
});

async function listen(reads: boolean, all: VoiceEvents, read: () => Promise<unknown> = () => new Promise(() => undefined)) {
  send.mockImplementation((type: MessageType) => (type === MessageType.TRANSCRIBE_AUDIO ? read() : Promise.resolve({ taken: true })));
  renderHook(() => useVoice(true, reads, 'en', '', all));
  await waitFor(() => expect(hear).not.toBeNull());
  sound(300, 0);
}

beforeEach(() => {
  hear = null;
  send.mockReset();
  vi.stubGlobal('AudioContext', FakeContext);
});
afterEach(() => vi.unstubAllGlobals());

describe('useVoice with a live model', () => {
  it('sends the sound as it is spoken and its end, with no speech-to-text at all', async () => {
    const all = events();
    await listen(false, all);
    sound(500, 0.4);
    expect(all.onBegin).toHaveBeenCalledWith(true);
    expect(audio()[0]).toMatchObject({ state: 'begin' });
    sound(1_000, 0);
    await waitFor(() => expect(all.onLive).toHaveBeenCalledWith(true));
    expect(audio().map(frame => frame.state).slice(-1)).toEqual(['end']);
    expect(send.mock.calls.some(call => call[0] === MessageType.TRANSCRIBE_AUDIO)).toBe(false);
    expect(all.onOver).toHaveBeenCalledTimes(1);
  });

  it('takes a whole command from the words and drops the sound', async () => {
    const all = events();
    await listen(true, all, () => Promise.resolve({ status: 'ok', text: 'scroll down', complete: true }));
    sound(500, 0.4);
    sound(350, 0);
    await waitFor(() => expect(all.onWords).toHaveBeenCalledWith('scroll down', expect.any(Number), expect.any(Number)));
    await waitFor(() => expect(audio().map(frame => frame.state)).toContain('drop'));
    expect(audio().some(frame => frame.state === 'end')).toBe(false);
  });

  it('gives the words when it has them, and later when it has not', async () => {
    let tell: (transcript: unknown) => void = () => undefined;
    const all = events();
    await listen(true, all, () => new Promise(done => { tell = done; }));
    sound(500, 0.4);
    sound(1_000, 0);
    await waitFor(() => expect(all.onLive).toHaveBeenCalled());
    expect(audio().find(frame => frame.state === 'end')?.text).toBeUndefined();
    tell({ status: 'ok', text: 'what is this' });
    await waitFor(() => expect(audio().slice(-1)[0]).toMatchObject({ state: 'words', text: 'what is this' }));
  });

  it('keeps two sentences apart when the words of the first come late', async () => {
    const tells: ((transcript: unknown) => void)[] = [];
    const all = events({ needsWords: () => true });
    await listen(true, all, () => new Promise(done => { tells.push(done); }));
    sound(500, 0.4);
    sound(1_000, 0);
    sound(500, 0.4);
    expect(audio().filter(frame => frame.state === 'end')).toEqual([]);
    tells[0]({ status: 'ok', text: 'the first' });
    await waitFor(() => expect(all.onWords).toHaveBeenCalledWith('the first', expect.any(Number), expect.any(Number)));
    expect(all.onOver).not.toHaveBeenCalled();
    sound(1_000, 0);
    tells[1]({ status: 'ok', text: 'the second' });
    await waitFor(() => expect(all.onLive).toHaveBeenCalledTimes(1));
    expect(audio().filter(frame => frame.state === 'end').map(frame => frame.text)).toEqual(['the second']);
    expect(all.onOver).toHaveBeenCalledTimes(1);
  });

  it('waits for the words when a wake word is set, and leaves its own voice out', async () => {
    const all = events({ needsWords: () => true, isEcho: text => text === 'my own answer' });
    let text = 'computer, what is this';
    await listen(true, all, () => Promise.resolve({ status: 'ok', text }));
    sound(500, 0.4);
    sound(1_000, 0);
    await waitFor(() => expect(audio().find(frame => frame.state === 'end')).toMatchObject({ text }));
    text = 'my own answer';
    sound(500, 0.4);
    sound(1_000, 0);
    await waitFor(() => expect(audio().slice(-1)[0].state).toBe('drop'));
    expect(all.onLive).toHaveBeenCalledTimes(1);
  });
});

describe('useVoice with a pause inside a sentence', () => {
  /** Two pieces of speech whose words come once both were spoken. */
  async function spoken(first: object, second: object, more: Partial<VoiceEvents> = {}) {
    const tells: ((transcript: unknown) => void)[] = [];
    const all = events({ toLive: () => false, ...more });
    await listen(true, all, () => new Promise(done => { tells.push(done); }));
    sound(500, 0.4);
    sound(1_000, 0);
    sound(500, 0.4);
    await act(async () => { tells[0]({ status: 'ok', ...first }); await Promise.resolve(); });
    sound(1_000, 0);
    await act(async () => { tells[1]?.({ status: 'ok', ...second }); await Promise.resolve(); });
    await waitFor(() => expect(all.onOver).toHaveBeenCalled());
    return vi.mocked(all.onWords).mock.calls.map(call => call[0]);
  }

  it('hands both pieces over together', async () => {
    expect(await spoken({ text: 'Hello, I am Sam.' }, { text: 'How are you, type that.' })).toEqual(['Hello, I am Sam. How are you, type that.']);
  });

  it('keeps a whole command apart, and waits for nothing while an answer is awaited', async () => {
    expect(await spoken({ text: 'what is this' }, { text: 'stop', complete: true })).toEqual(['what is this', 'stop']);
    expect(await spoken({ text: 'the first' }, { text: 'the second' }, { mayGoOn: () => false })).toEqual(['the first', 'the second']);
  });

  it('lets the first go alone when nothing was said after it', async () => {
    expect(await spoken({ text: 'what is this' }, { text: '' })).toEqual(['what is this']);
  });
});
