import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { VoiceSession, VoiceSettings, VoiceState } from '../types';

const send = vi.fn();
const listeners = new Map<string, Set<(message: { payload: unknown }) => void>>();
const subscribe = (type: string, listener: (message: { payload: unknown }) => void) => {
  const all = listeners.get(type) ?? new Set();
  listeners.set(type, all);
  all.add(listener);
  return () => { all.delete(listener); };
};
const bridge = { send, subscribe, isConnected: true };
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

import { VoiceControlPage } from '..';

const idle: VoiceSession = {
  phase: 'idle', command: '', step: null, answer: '', log: [], question: null, queue: [], held: false,
  dictating: false, learning: null, numbered: false, watching: null, oneWindow: null, card: null, tokens: 0, cost: null,
};
const settings = {
  config: { mode: 'act', localModel: 'small', confirmByVoice: true, speak: false, wakeWord: '' },
  notice: null, history: [],
  speech: { available: true, models: [{ name: 'turkish', size: 259_000_000, installed: false }, { name: 'small', size: 199_000_000, installed: false }], installing: null, error: null },
} as unknown as VoiceSettings;
let state: VoiceState;
let spoken = false;

function show() {
  return render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <VoiceControlPage />
    </QueryClientProvider>,
  );
}

function push(session: Partial<VoiceSession>) {
  act(() => listeners.get(MessageType.VOICE_CONTROL_EVENT)?.forEach(listener => listener({ payload: { ...state, session: { ...idle, ...session } } })));
}

const sent = (type: MessageType) => send.mock.calls.filter(call => call[0] === type).map(call => call[1]);

beforeEach(() => {
  send.mockReset();
  listeners.clear();
  spoken = false;
  state = { open: true, session: idle, speechReady: false, speechLocal: true, speechModel: 'small', live: false };
  send.mockImplementation((type: MessageType) => Promise.resolve(
    type === MessageType.START_VOICE_CONTROL ? state
      : type === MessageType.GET_VOICE_CONTROL ? { ...settings, config: { ...settings.config, speak: spoken } }
      : type === MessageType.SEND_VOICE_COMMAND ? { taken: true } : {},
  ));
});

describe('VoiceControlPage', () => {
  it('starts the helper and offers the speech model when there is none', async () => {
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Download' }));
    expect(sent(MessageType.START_VOICE_CONTROL)).toHaveLength(1);
    expect(sent(MessageType.INSTALL_SPEECH_ENGINE)).toEqual([{ model: 'small' }]);
  });

  it('sends a written command after the other program has the keyboard again', async () => {
    show();
    fireEvent.click(await screen.findByRole('button', { name: 'Write instead of speaking' }));
    const field = screen.getByRole('textbox');
    fireEvent.change(field, { target: { value: ' open the calculator ' } });
    fireEvent.submit(field);
    await waitFor(() => expect(sent(MessageType.SEND_VOICE_COMMAND)).toHaveLength(1));
    expect(sent(MessageType.SEND_VOICE_COMMAND)[0]).toMatchObject({ text: 'open the calculator', spoken: false });
    expect(sent(MessageType.FOCUS_VOICE_CONTROL)).toEqual([{ focused: true }, { focused: false }]);
  });

  it('shows the step under way and stops it', async () => {
    show();
    await screen.findByRole('status');
    push({ phase: 'acting', command: 'save it', step: { do: 'click', target: 'Save' } });
    expect(screen.getByRole('status')).toHaveTextContent('Clicks “Save”');
    fireEvent.click(screen.getByRole('button', { name: /^Stop/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(sent(MessageType.CONTROL_VOICE)).toEqual([{ action: 'stop' }, { action: 'pause' }]);
  });

  it('answers the question it shows, by its number', async () => {
    show();
    await screen.findByRole('status');
    push({ phase: 'asking', question: { id: 7, effect: 'deletes', step: { do: 'click', target: 'Delete' }, clickOnly: true, window: 'Mail' } });
    const dialog = screen.getByRole('alertdialog');
    expect(dialog).toHaveTextContent('This deletes something.');
    expect(dialog).toHaveTextContent('only a click says yes');
    fireEvent.click(screen.getByRole('button', { name: 'Yes, do it' }));
    expect(sent(MessageType.CONTROL_VOICE)).toEqual([{ action: 'yes', id: 7 }]);
  });

  it('says what it looks out for and which window it keeps to, and ends both', async () => {
    show();
    await screen.findByRole('status');
    push({ watching: 'the build is done', oneWindow: 'Mail' });
    expect(screen.getByText('Looking out for: the build is done')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Stop looking out' }));
    fireEvent.click(screen.getByRole('button', { name: 'Use all windows' }));
    expect(sent(MessageType.CONTROL_VOICE)).toEqual([{ action: 'stop_watching' }, { action: 'all_windows' }]);
  });

  it('lists what a self check found, its own microphone first', async () => {
    show();
    await screen.findByRole('status');
    push({ log: [{ id: 3, kind: 'check', parts: [
      { part: 'hands', ok: true, detail: 'Mail', ms: 40 }, { part: 'model', ok: false, detail: 'No key.', ms: 3 },
    ] }] });
    const lines = screen.getAllByRole('listitem').map(line => line.textContent);
    expect(lines[0]).toContain('Microphone does not work');
    expect(lines[1]).toBe('Screen, mouse and keyboard works · Mail · 40 ms');
    expect(lines[2]).toBe('Model does not work · No key.');
  });

  it('needs no speech-to-text with a live model, and names speech it has no words of', async () => {
    state = { ...state, live: true };
    show();
    await screen.findByRole('status');
    expect(screen.queryByRole('button', { name: 'Download' })).toBeNull();
    push({ queue: [''], log: [{ id: 1, kind: 'you', text: '' }] });
    expect(screen.getByText('Next: (by voice)')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(screen.getByText('(by voice)')).toBeInTheDocument();
  });

  it('reads out an answer only when the user did not hear it already', async () => {
    const speak = vi.fn();
    vi.stubGlobal('speechSynthesis', { cancel: vi.fn(), getVoices: () => [], speak });
    vi.stubGlobal('SpeechSynthesisUtterance', class { constructor(readonly text: string) {} });
    spoken = true;
    show();
    await screen.findByRole('status');
    push({ log: [{ id: 1, kind: 'said', text: 'Opened.', spoken: true }] });
    expect(speak).not.toHaveBeenCalled();
    push({ log: [{ id: 2, kind: 'said', text: 'It is 14:30.' }] });
    await waitFor(() => expect(speak).toHaveBeenCalledTimes(1));
    vi.unstubAllGlobals();
  });

  it('copies the answer', async () => {
    show();
    await screen.findByRole('status');
    push({ answer: 'It is 14:30.', log: [{ id: 1, kind: 'said', text: 'It is 14:30.' }] });
    fireEvent.click(screen.getByRole('button', { name: 'Copy the answer' }));
    expect(sent(MessageType.CONTROL_VOICE)).toEqual([{ action: 'copy_answer' }]);
  });

  it('keeps the newest line of the log in view', async () => {
    const height = vi.spyOn(HTMLElement.prototype, 'scrollHeight', 'get').mockReturnValue(345);
    show();
    await screen.findByRole('status');
    push({ log: [{ id: 1, kind: 'you', text: 'scroll down' }] });
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    const list = screen.getByRole('list');
    expect(list.scrollTop).toBe(345);
    // Read back a little, then something new is said.
    list.scrollTop = 0;
    push({ log: [{ id: 1, kind: 'you', text: 'scroll down' }, { id: 2, kind: 'you', text: 'open Notepad' }] });
    expect(list.scrollTop).toBe(345);
    height.mockRestore();
  });

  it('says when it stopped working, and starts again on a click', async () => {
    show();
    await screen.findByRole('status');
    act(() => listeners.get(MessageType.VOICE_CONTROL_EVENT)?.forEach(listener => listener({ payload: { ...state, open: false, session: null } })));
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(sent(MessageType.START_VOICE_CONTROL)).toHaveLength(2);
  });

  it('shows the answer, and the reason when something failed', async () => {
    show();
    await screen.findByRole('status');
    push({ answer: 'It is 14:30.', log: [{ id: 1, kind: 'said', text: 'It is 14:30.' }] });
    expect(screen.getByText('It is 14:30.')).toBeInTheDocument();
    push({ answer: 'used up', log: [{ id: 3, kind: 'error', code: 'token_limit', text: 'used up' }] });
    expect(screen.getByRole('alert')).toHaveTextContent('The model used up the limit you set');
    expect(screen.queryByText('used up')).not.toBeInTheDocument();
    push({ log: [{ id: 2, kind: 'error', text: 'The gateway did not answer.' }] });
    expect(screen.getByRole('alert')).toHaveTextContent('The gateway did not answer.');
  });
});
