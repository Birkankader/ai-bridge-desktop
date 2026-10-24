import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { MessageType } from '@/shared';

/**
 * Dictating several times in a row has to append, not prepend.
 *
 * Saying "hi", then "hello", then "welcome" produced
 * "Welcome. Hello. Hi." — each recording landed in front of the last.
 *
 * The cause is the caret. Each recording anchors at whatever caret the composer
 * reports, and the composer's editable layer resets the caret to the start
 * whenever its content is replaced wholesale. Dictation replaced the content
 * and never moved the caret back, so every recording after the first started
 * from 0.
 *
 * These tests model that composer: the caret is real state that dictation must
 * update through `setValue`, exactly as paste already does.
 */

const subscribers = new Map<string, (message: IPCMessage) => void>();

const sendMock = vi.fn((type: string, _payload?: Record<string, unknown>) => {
  if (type === MessageType.START_DICTATION) return Promise.resolve({ status: 'ok' });
  return Promise.resolve({});
});

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send: sendMock,
    sendRaw: vi.fn(),
    subscribe: (type: string, handler: (message: IPCMessage) => void) => {
      subscribers.set(type, handler);
      return () => subscribers.delete(type);
    },
    lastError: null,
  }),
}));

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: { voice: {} } }),
}));

vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({ settings: { language: 'ko' } }),
}));

vi.mock('../microphone', async () => {
  const actual = await vi.importActual<typeof import('../microphone')>('../microphone');
  return {
    ...actual,
    startMicrophone: vi.fn(() => Promise.resolve({ stop: vi.fn() })),
  };
});

import { useDictation, DictationState } from '../useDictation';

function deliverTranscript(text: string, isFinal: boolean) {
  const handler = subscribers.get(MessageType.DICTATION_TRANSCRIPT);
  if (!handler) throw new Error('nothing subscribed to DICTATION_TRANSCRIPT');
  handler({
    type: MessageType.DICTATION_TRANSCRIPT,
    payload: { text, isFinal },
    timestamp: 0,
  } as IPCMessage);
}

/**
 * A composer that behaves like the real one: replacing its content resets the
 * caret to 0 unless the writer says where to put it.
 */
function renderComposer(initial = '', initialCaret = initial.length) {
  const box = { value: initial, caret: initialCaret };
  const hook = renderHook(() =>
    useDictation(() => ({
      value: box.value,
      caret: box.caret,
      setValue: (next: string, caret?: number) => {
        box.value = next;
        // The editable layer's reset — the behaviour that caused the bug.
        box.caret = caret ?? 0;
      },
    })),
  );
  return { hook, box };
}

/** One full press-record-speak-stop cycle. */
async function dictate(hook: ReturnType<typeof renderComposer>['hook'], phrase: string) {
  await act(async () => {
    await hook.result.current.start();
  });
  expect(hook.result.current.state).toBe(DictationState.Listening);
  await act(async () => deliverTranscript(phrase, true));
  await act(async () => {
    await hook.result.current.stop();
  });
}

describe('useDictation — consecutive recordings keep their order', () => {
  beforeEach(() => {
    subscribers.clear();
    sendMock.mockClear();
  });

  it('appends each recording after the last instead of prepending', async () => {
    const { hook, box } = renderComposer();

    await dictate(hook, 'hi');
    await dictate(hook, 'hello');
    await dictate(hook, 'welcome');

    expect(box.value).toBe('hi hello welcome');
  });

  it('appends after text the user typed before speaking', async () => {
    const { hook, box } = renderComposer('first');

    await dictate(hook, 'hello');

    expect(box.value).toBe('first hello');
  });

  it('leaves the caret at the end of the dictated run', async () => {
    // This is the whole fix: the next recording reads this caret, so a stale 0
    // here is what ran the phrases backwards.
    const { hook, box } = renderComposer();

    await dictate(hook, 'hi');

    expect(box.caret).toBe('hi'.length);
  });

  it('moves the caret as interim text is revised, not only when it settles', async () => {
    // Interim transcripts rewrite the box too. Leaving the caret behind during
    // them would strand it mid-phrase if recording ended on an interim.
    const { hook, box } = renderComposer();
    await act(async () => {
      await hook.result.current.start();
    });

    await act(async () => deliverTranscript('hel', false));

    expect(box.caret).toBe('hel'.length);
  });

  it('honours a caret the user placed, rather than always appending', async () => {
    // Dictating mid-sentence still has to splice there.
    const { hook, box } = renderComposer('AB', 1);

    await dictate(hook, 'middle');

    expect(box.value).toBe('A middle B');
  });
});

/**
 * Telling the backend to stop is best effort.
 *
 * The backend ends a dictation with the socket, so a STOP_DICTATION that
 * rejects (the bridge dropped mid-stop) must neither strand the composer in
 * "Finishing" nor escape as an unhandled rejection.
 */
describe('useDictation — STOP_DICTATION fails', () => {
  beforeEach(() => {
    subscribers.clear();
    sendMock.mockClear();
    sendMock.mockImplementation((type: string) => {
      if (type === MessageType.STOP_DICTATION) return Promise.reject(new Error('Bridge disconnected'));
      if (type === MessageType.START_DICTATION) return Promise.resolve({ status: 'ok' });
      return Promise.resolve({});
    });
  });

  afterEach(() => {
    sendMock.mockImplementation((type: string) => {
      if (type === MessageType.START_DICTATION) return Promise.resolve({ status: 'ok' });
      return Promise.resolve({});
    });
  });

  it('still returns to Idle when stopping, and keeps what was dictated', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const { hook, box } = renderComposer();

    await dictate(hook, 'hi');

    expect(hook.result.current.state).toBe(DictationState.Idle);
    expect(box.value).toBe('hi');
    expect(warned).toHaveBeenCalledWith('[useDictation] STOP_DICTATION failed', expect.any(Error));
    warned.mockRestore();
  });

  it('ends the session without an unhandled rejection when the user edits the box mid-dictation', async () => {
    // The "their edit wins" path stops the backend without awaiting it.
    const { hook, box } = renderComposer();
    await act(async () => {
      await hook.result.current.start();
    });
    await act(async () => deliverTranscript('hello', false));
    box.value = 'the user typed over it';

    await act(async () => deliverTranscript('hello world', false));

    expect(sendMock).toHaveBeenCalledWith(MessageType.STOP_DICTATION, {});
    expect(hook.result.current.state).toBe(DictationState.Idle);
    expect(box.value).toBe('the user typed over it');
  });
});
