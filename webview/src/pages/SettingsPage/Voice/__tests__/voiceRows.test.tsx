import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { SpeechModelName, VoiceSettings } from '@/pages/VoiceControlPage/types';
import { VoiceMicrophoneRow, VoiceSpeechRow } from '../VoiceHearingRows';
import { VoiceShortcutRow } from '../VoiceShortcutRow';
import { VoiceClapRow, VoiceSpeakRow } from '../VoiceWorkRows';

const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, subscribe: () => () => undefined, isConnected: true }),
}));

const MODELS: SpeechModelName[] = ['turkish', 'base', 'small', 'turbo'];

/** What the core answers: speech read here or by a provider, and which models are downloaded. */
function voice({
  local = true, ready = false, live = false, installed = [] as SpeechModelName[], installing = null as SpeechModelName | null,
  shortcutError = null as string | null, microphone = '',
} = {}) {
  return {
    config: { shortcut: 'Ctrl+Alt+J', speak: false, clapStop: false, speech: 'auto', localModel: 'auto', microphone },
    notice: null,
    shortcutError,
    state: { open: false, session: null, speechReady: ready, speechLocal: local, speechModel: 'turkish', live },
    history: [],
    speech: { available: true, installing: installing && { model: installing, done: 1, total: 4 }, error: null, models: MODELS.map(name => ({ name, size: 60_000_000, installed: installed.includes(name) })) },
  } as unknown as VoiceSettings;
}

let answer: VoiceSettings;
let refuse = '';
let refused: MessageType = MessageType.SAVE_VOICE_CONTROL;

function show(rows: React.ReactNode) {
  return render(<QueryClientProvider client={new QueryClient()}>{rows}</QueryClientProvider>);
}

beforeEach(() => {
  refuse = '';
  refused = MessageType.SAVE_VOICE_CONTROL;
  answer = voice();
  send.mockReset();
  send.mockImplementation((type: MessageType) => (
    type === refused && refuse ? Promise.reject(new Error(refuse)) : Promise.resolve(answer)
  ));
});

describe('where speech is read', () => {
  it('says that nothing reads it yet while no model is downloaded', async () => {
    show(<VoiceSpeechRow />);
    expect(await screen.findByText(/Speech is not read yet: the speech models download by themselves/)).toBeInTheDocument();
    expect(screen.queryByText('Now: on this computer.')).not.toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: /^Download: / })).toHaveLength(4);
  });

  it('says where it is read once a model is there', async () => {
    answer = voice({ ready: true, installed: ['turkish'] });
    show(<VoiceSpeechRow />);
    expect(await screen.findByText('Now: on this computer.')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: /^Download: / })).toHaveLength(3);
  });

  it('offers no downloads while a provider reads it, only the way to delete what is here', async () => {
    answer = voice({ local: false, ready: true, installed: ['small'] });
    show(<VoiceSpeechRow />);
    expect(await screen.findByText(/the speech-to-text model of the profile/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Download/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Use/ })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Delete/ }));
    expect(send).toHaveBeenCalledWith(MessageType.REMOVE_SPEECH_ENGINE, { model: 'small' });
  });

  it('says what the profile needs when it cannot read speech', async () => {
    answer = voice({ local: false });
    show(<VoiceSpeechRow />);
    expect(await screen.findByText(/the profile needs a key and a speech-to-text model \(Settings › Agents & models\)/)).toBeInTheDocument();
  });

  it('says that a live model hears the user itself', async () => {
    answer = voice({ live: true });
    show(<VoiceSpeechRow />);
    expect(await screen.findByText('Now: the live model hears you itself.')).toBeInTheDocument();
  });

  it('keeps a running download in sight after a provider was chosen', async () => {
    answer = voice({ local: false, ready: true, installing: 'small' });
    show(<VoiceSpeechRow />);
    expect(await screen.findByRole('progressbar', { name: 'Download' })).toBeInTheDocument();
  });

  it('changes to a downloaded model only when the download worked', async () => {
    refused = MessageType.INSTALL_SPEECH_ENGINE;
    refuse = 'No connection';
    show(<VoiceSpeechRow />);
    const saves = () => send.mock.calls.filter(([type]) => type === MessageType.SAVE_VOICE_CONTROL);
    fireEvent.click((await screen.findAllByRole('button', { name: /^Download: / }))[1]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.INSTALL_SPEECH_ENGINE, { model: 'base' }, expect.anything()));
    await act(async () => { await Promise.resolve(); });
    expect(saves()).toEqual([]);
    refuse = '';
    fireEvent.click(screen.getAllByRole('button', { name: /^Download: / })[1]);
    await waitFor(() => expect(saves()).toEqual([[MessageType.SAVE_VOICE_CONTROL, { patch: { localModel: 'base' } }]]));
  });
});

describe('a voice row', () => {
  it('says itself that it could not be saved, and leaves the other rows alone', async () => {
    refuse = 'The disk is full';
    show(<><div data-testid="speak"><VoiceSpeakRow /></div><div data-testid="clap"><VoiceClapRow /></div></>);
    fireEvent.click(await screen.findByRole('switch', { name: 'Say the answers aloud' }));
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('The disk is full'));
    expect(screen.getByTestId('speak')).toContainElement(screen.getByRole('alert'));
    expect(screen.getByTestId('clap')).not.toContainElement(screen.getByRole('alert'));
  });

  it('says on the shortcut that another program holds it', async () => {
    answer = voice({ shortcutError: 'Ctrl+Alt+J is taken' });
    show(<VoiceShortcutRow />);
    expect(await screen.findByRole('alert')).toHaveTextContent('Ctrl+Alt+J is taken');
    expect(screen.getByRole('button', { name: 'Shortcut: Ctrl+Alt+J' })).toBeInTheDocument();
  });

  it('does not call a microphone unplugged while it cannot read the names', async () => {
    answer = voice({ microphone: 'Desk mic' });
    show(<VoiceMicrophoneRow />);
    expect(await screen.findByRole('combobox', { name: 'Microphone' })).toHaveTextContent(/^Desk mic$/);
  });
});
