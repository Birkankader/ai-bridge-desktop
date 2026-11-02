import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeSystemPromptRow } from '../Model/NativeSystemPromptRow';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const view = { text: 'default prompt', defaultText: 'default prompt', custom: false };

function renderRow() {
  render(<NativeSystemPromptRow />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
  return screen.getByLabelText('System prompt');
}

beforeEach(() => {
  send.mockReset().mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.UPDATE_NATIVE_SYSTEM_PROMPT) return { ...view, text: payload?.text, custom: true };
    return view;
  });
});

describe('native system prompt row', () => {
  it('saves an edit when focus leaves and skips an unchanged box', async () => {
    const box = renderRow();
    await waitFor(() => expect(box).toHaveValue('default prompt'));
    fireEvent.blur(box);
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_SYSTEM_PROMPT, expect.anything());
    expect(screen.getByRole('button', { name: 'Restore default' })).toBeDisabled();
    fireEvent.change(box, { target: { value: 'Only GIS work.' } });
    fireEvent.blur(box);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.UPDATE_NATIVE_SYSTEM_PROMPT, { text: 'Only GIS work.' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Restore default' })).toBeEnabled());
  });

  it('restores the default on request', async () => {
    send.mockImplementation(async (type: string) => (
      type === MessageType.DELETE_NATIVE_SYSTEM_PROMPT ? view : { ...view, text: 'edited', custom: true }));
    const box = renderRow();
    await waitFor(() => expect(box).toHaveValue('edited'));
    fireEvent.click(screen.getByRole('button', { name: 'Restore default' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_SYSTEM_PROMPT));
    await waitFor(() => expect(box).toHaveValue('default prompt'));
  });

  it('shows a refused save and the notice of an unusable file', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.UPDATE_NATIVE_SYSTEM_PROMPT) throw new Error('The system prompt is empty.');
      return { ...view, notice: 'native-system-prompt.md is unreadable' };
    });
    const box = renderRow();
    expect(await screen.findByRole('status')).toHaveTextContent('native-system-prompt.md is unreadable');
    await waitFor(() => expect(box).toHaveValue('default prompt'));
    fireEvent.change(box, { target: { value: '' } });
    fireEvent.blur(box);
    expect(await screen.findByRole('alert')).toHaveTextContent('The system prompt is empty.');
  });
});
