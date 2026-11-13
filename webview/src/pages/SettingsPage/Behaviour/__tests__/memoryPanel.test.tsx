import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type NativeMemoryView } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { MemoryPanel } from '../MemoryPanel';

const view = (over: Partial<NativeMemoryView> = {}): NativeMemoryView => ({
  enabled: true,
  entries: [
    { key: 'tone', text: 'Answer in Turkish.', createdAt: '2026-11-05T09:00:00.000Z', updatedAt: '2026-11-05T09:00:00.000Z', source: 'settings' },
    { key: 'style', text: 'Short sentences.', createdAt: '2026-11-05T09:00:00.000Z', updatedAt: '2026-11-05T09:00:00.000Z', source: 'chat', sessionId: 's1' },
  ],
  bytes: 50,
  ...over,
});

beforeEach(() => {
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_MEMORY) return view();
    if (type === MessageType.UPDATE_NATIVE_MEMORY) return view({ enabled: payload.enabled as boolean });
    if (type === MessageType.UPDATE_NATIVE_MEMORY_ENTRY) return view();
    if (type === MessageType.CREATE_NATIVE_MEMORY_ENTRY) return view();
    if (type === MessageType.DELETE_NATIVE_MEMORY_ENTRY) return view({ entries: [] });
    throw new Error(`unexpected ${type}`);
  });
});

const row = (key: string) => document.querySelector(`[data-memory-entry="${key}"]`) as HTMLElement;

describe('MemoryPanel', () => {
  it('lists the entries with their size, and marks one a chat saved', async () => {
    render(<MemoryPanel />);
    expect(await screen.findByDisplayValue('Answer in Turkish.')).toBeInTheDocument();
    expect(screen.getByText('Entries: 2 · bytes: 50')).toBeInTheDocument();
    // The list says whose memory it is, now that projects have their own below it.
    expect(within(screen.getByRole('region', { name: 'For every chat' })).getByRole('heading', { name: 'For every chat' })).toBeInTheDocument();
    expect(within(row('style')).getByText('Saved from a chat')).toBeInTheDocument();
    expect(within(row('tone')).queryByText('Saved from a chat')).toBeNull();
    expect(screen.getByRole('switch', { name: 'Use memory' })).toBeChecked();
  });

  it('turns memory off with the switch', async () => {
    render(<MemoryPanel />);
    fireEvent.click(await screen.findByRole('switch', { name: 'Use memory' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY, { enabled: false }));
    expect(await screen.findByText('Off: nothing is added to chats and the agent cannot save.')).toBeInTheDocument();
  });

  it('saves a changed text when it is left, and nothing when it is not changed', async () => {
    render(<MemoryPanel />);
    const input = await screen.findByDisplayValue('Answer in Turkish.');
    fireEvent.blur(input);
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, expect.anything());
    fireEvent.change(input, { target: { value: 'Answer briefly.' } });
    fireEvent.blur(input);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, { key: 'tone', text: 'Answer briefly.' }));
  });

  it('saves a text on Enter, since a text is one line, and takes one of any length', async () => {
    render(<MemoryPanel />);
    const input = await screen.findByDisplayValue('Answer in Turkish.') as HTMLTextAreaElement;
    expect(input.maxLength).toBe(-1);
    const long = 'x'.repeat(2000);
    input.focus();
    fireEvent.change(input, { target: { value: long } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, { key: 'tone', text: long }));
  });

  it('adds an entry from a form that stays folded until asked for, and deletes one', async () => {
    render(<MemoryPanel />);
    await screen.findByDisplayValue('Answer in Turkish.');
    expect(screen.queryByLabelText('Name')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Add an entry' }));
    const add = screen.getByRole('button', { name: 'Add' });
    expect(add).toBeDisabled();
    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'editor' } });
    fireEvent.change(screen.getByLabelText('Text'), { target: { value: 'Uses Neovim.' } });
    fireEvent.click(add);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_MEMORY_ENTRY, { key: 'editor', text: 'Uses Neovim.' }));
    await waitFor(() => expect(screen.queryByLabelText('Name')).toBeNull());

    fireEvent.click(within(row('tone')).getByRole('button', { name: 'Delete: tone' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: 'tone' }));
    expect(await screen.findByText(/Nothing saved yet/)).toBeInTheDocument();
  });

  it('shows a refused change and the notice of a file that cannot be used', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MEMORY) return view({ enabled: false, entries: [], bytes: 0, notice: 'The memory is not valid, so it is off.' });
      throw new Error('Memory could not be saved.');
    });
    render(<MemoryPanel />);
    expect(await screen.findByRole('status')).toHaveTextContent('The memory is not valid');
    fireEvent.click(screen.getByRole('switch', { name: 'Use memory' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('could not be saved');
  });

  it('puts a refused edit back to the saved text and keeps focus in the list after a delete', async () => {
    render(<MemoryPanel />);
    const input = await screen.findByDisplayValue('Answer in Turkish.');
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_MEMORY) return view();
      throw new Error('That text is not allowed.');
    });
    fireEvent.change(input, { target: { value: 'bad\u0007text' } });
    fireEvent.blur(input);
    expect(await screen.findByRole('alert')).toHaveTextContent('not allowed');
    expect(await screen.findByDisplayValue('Answer in Turkish.')).toBeInTheDocument();
    expect(screen.queryByDisplayValue('bad\u0007text')).toBeNull();

    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.DELETE_NATIVE_MEMORY_ENTRY) return view({ entries: [view().entries[1]] });
      return view();
    });
    const del = within(row('tone')).getByRole('button', { name: 'Delete: tone' });
    del.focus();
    fireEvent.click(del);
    await waitFor(() => expect(row('tone')).toBeNull());
    await waitFor(() => expect(within(row('style')).getByRole('button', { name: 'Delete: style' })).toHaveFocus());
  });

  it('keeps the switch usable while an entry save is in flight, and shows its label', async () => {
    render(<MemoryPanel />);
    await screen.findByDisplayValue('Answer in Turkish.');
    expect(screen.getByText('Use memory')).toBeInTheDocument();
    let release: () => void = () => {};
    bridge.send.mockImplementation((type: string) => {
      if (type === MessageType.UPDATE_NATIVE_MEMORY_ENTRY) return new Promise(resolve => { release = () => resolve(view()); });
      return Promise.resolve(view({ enabled: false }));
    });
    const input = screen.getByDisplayValue('Answer in Turkish.');
    fireEvent.change(input, { target: { value: 'Answer briefly.' } });
    fireEvent.blur(input);
    expect(screen.getByRole('switch', { name: 'Use memory' })).not.toBeDisabled();
    release();
  });

  it('moves focus into the name field when the add form opens', async () => {
    render(<MemoryPanel />);
    await screen.findByDisplayValue('Answer in Turkish.');
    fireEvent.click(screen.getByRole('button', { name: 'Add an entry' }));
    await waitFor(() => expect(screen.getByLabelText('Name')).toHaveFocus());
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Add an entry' })).toHaveFocus());
  });
});
