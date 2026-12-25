import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { beforeEach, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { VoiceConfig, VoiceRoutine, VoiceSettings } from '@/pages/VoiceControlPage/types';
import { VoiceMemoryPanel } from '../VoiceMemoryPanel';

const remote = vi.hoisted(() => ({ page: false }));
vi.mock('@/config/environment', async original => ({
  ...await original<typeof import('@/config/environment')>(), isRemotePage: () => remote.page,
}));
const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, subscribe: () => () => undefined, isConnected: true }),
}));

const routine = (id: string, name: string): VoiceRoutine => ({ id, name, commands: ['open Mail'], steps: [], createdAt: '2026-12-25T00:00:00Z' });
let config: Pick<VoiceConfig, 'routines' | 'memories'>;
let refuse = '';
const answer = () => ({ config, history: [], notice: null, shortcutError: null, state: {} }) as unknown as VoiceSettings;
const saves = () => send.mock.calls.filter(([type]) => type === MessageType.SAVE_VOICE_CONTROL).map(([, payload]) => payload);
const show = () => render(<QueryClientProvider client={new QueryClient()}><VoiceMemoryPanel /></QueryClientProvider>);

beforeEach(() => {
  remote.page = false;
  refuse = '';
  config = { routines: [routine('r1', 'Morning')], memories: [] };
  send.mockReset();
  send.mockImplementation(async (type: MessageType, payload: { patch?: Partial<VoiceConfig> }) => {
    if (type === MessageType.SAVE_VOICE_CONTROL) {
      if (refuse) throw new Error(refuse);
      config = { ...config, ...payload.patch };
    }
    return answer();
  });
});

it('deletes one routine and keeps what was taught since the page opened', async () => {
  show();
  await screen.findByText('Morning');
  config = { ...config, routines: [...config.routines, routine('r2', 'Taught meanwhile')] };
  fireEvent.click(screen.getByRole('button', { name: 'Delete Morning' }));
  expect(await screen.findByText('Taught meanwhile')).toBeInTheDocument();
  expect(saves()).toEqual([{ patch: { routines: [routine('r2', 'Taught meanwhile')] } }]);
});

it('keeps what was typed into a routine until it is saved', async () => {
  refuse = 'The disk is full';
  show();
  fireEvent.click(await screen.findByRole('button', { name: 'Write a routine' }));
  fireEvent.change(screen.getByRole('textbox', { name: 'What you say to run it' }), { target: { value: 'Evening' } });
  fireEvent.change(screen.getByRole('textbox', { name: 'Commands, one on each line' }), { target: { value: 'close Mail' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByRole('alert')).toHaveTextContent('The disk is full');
  expect(screen.getByRole('textbox', { name: 'What you say to run it' })).toHaveValue('Evening');
  refuse = '';
  await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
  fireEvent.click(screen.getByRole('button', { name: 'Save' }));
  expect(await screen.findByText('Evening')).toBeInTheDocument();
  expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  expect(config.routines.map(entry => entry.name)).toEqual(['Morning', 'Evening']);
});

it('only shows them on a paired device', async () => {
  remote.page = true;
  show();
  expect(await screen.findByText('Morning')).toBeInTheDocument();
  expect(screen.queryByRole('button')).not.toBeInTheDocument();
});
