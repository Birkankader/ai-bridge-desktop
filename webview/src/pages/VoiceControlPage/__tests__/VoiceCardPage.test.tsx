import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { VoiceCard } from '../types';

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

import { VoiceCardPage } from '../VoiceCardPage';

const written: VoiceCard = { id: 1, title: 'Teklif', text: '**Ali** yanıt bekliyor.\n\n1. Oku\n2. Yanıtla', writing: false };
const state = (card: VoiceCard | null) => ({ open: true, session: { card } });

function show(card: VoiceCard | null) {
  send.mockImplementation((type: MessageType) => Promise.resolve(
    type === MessageType.GET_VOICE_CONTROL ? { config: { skin: 'dark' }, state: state(card) } : {},
  ));
  return render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <VoiceCardPage />
    </QueryClientProvider>,
  );
}

function push(card: VoiceCard | null) {
  act(() => listeners.get(MessageType.VOICE_CONTROL_EVENT)?.forEach(listener => listener({ payload: state(card) })));
}

beforeEach(() => {
  send.mockReset();
  listeners.clear();
});

describe('VoiceCardPage', () => {
  it('draws what the model wrote, in the bar\'s look', async () => {
    show(written);
    expect(await screen.findByRole('heading', { name: 'Teklif' })).toBeInTheDocument();
    expect(screen.getByText('Ali').tagName).toBe('STRONG');
    expect(screen.getAllByRole('listitem').map(item => item.textContent)).toEqual(['Oku', 'Yanıtla']);
    expect(screen.getByTestId('voice-card')).toHaveAttribute('data-skin', 'dark');
  });

  it('never makes a link or a picture of what stood on the screen', async () => {
    const { container } = show({ ...written, text: '[tıkla](https://example.com) ![x](https://example.com/x.png) <img src=x>' });
    await screen.findByTestId('voice-card');
    expect(container.querySelector('a, img')).toBeNull();
  });

  it('fills while it is written, and can be copied when it is whole', async () => {
    show({ ...written, title: '', text: 'Ali yanıt', writing: true });
    expect(await screen.findByRole('heading', { name: 'Answer' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Copy' })).toBeDisabled();
    expect(screen.getByRole('status', { name: 'Being written' })).toBeInTheDocument();
    push(written);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Copy' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Copy' }));
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeInTheDocument();
    expect(send).toHaveBeenCalledWith(MessageType.CONTROL_VOICE, { action: 'copy_card' });
  });

  it('is closed with its X and moved by its head', async () => {
    show(written);
    fireEvent.pointerDown(await screen.findByRole('heading', { name: 'Teklif' }), { button: 0 });
    expect(send).toHaveBeenCalledWith(MessageType.WINDOW_START_DRAGGING, {});
    fireEvent.click(screen.getByRole('button', { name: 'Close the card' }));
    expect(send).toHaveBeenCalledWith(MessageType.CONTROL_VOICE, { action: 'close_card' });
    push(null);
    await waitFor(() => expect(screen.queryByTestId('voice-card')).toBeNull());
  });
});
