import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { NativeSystemPromptRow } from '../Model/NativeSystemPromptRow';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const view = { text: 'default prompt', defaultText: 'default prompt', custom: false };

async function renderRow() {
  render(<NativeSystemPromptRow />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
  const edit = screen.getByRole('button', { name: 'Edit: System prompt' });
  await waitFor(() => expect(edit).toBeEnabled());
  return edit;
}

async function openBox() {
  fireEvent.click(await renderRow());
  return screen.getByLabelText('System prompt');
}

beforeEach(() => {
  send.mockReset().mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.UPDATE_NATIVE_SYSTEM_PROMPT) return { ...view, text: payload?.text, custom: true };
    return view;
  });
});

describe('native system prompt row', () => {
  it('says in one line that the text is the app\'s own, and opens it on request', async () => {
    const button = await renderRow();
    expect(screen.getByText('Default text')).toBeInTheDocument();
    expect(screen.queryByLabelText('System prompt')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Restore default' })).toBeNull();
    expect(button).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(button);
    expect(screen.getByLabelText('System prompt')).toHaveValue('default prompt');
    expect(button).toHaveAttribute('aria-expanded', 'true');
    // The same button, so the keyboard stays on it.
    expect(button).toHaveTextContent('Done');
    fireEvent.click(button);
    expect(screen.queryByLabelText('System prompt')).toBeNull();
  });

  it('says that a changed text is changed', async () => {
    send.mockResolvedValue({ ...view, text: 'edited', custom: true });
    await renderRow();
    expect(screen.getByText('Changed')).toBeInTheDocument();
    expect(screen.queryByText('Default text')).toBeNull();
  });

  it('saves what was typed when the box is closed, and still says a refusal', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.UPDATE_NATIVE_SYSTEM_PROMPT) throw new Error('The disk is full.');
      return view;
    });
    const box = await openBox();
    // A click does not move the focus to a button in WebKit, so the box is still the focused one.
    box.focus();
    fireEvent.change(box, { target: { value: 'Only GIS work.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Done: System prompt' }));
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_SYSTEM_PROMPT, { text: 'Only GIS work.' });
    expect(await screen.findByRole('alert')).toHaveTextContent('The disk is full.');
    // What was typed is not lost.
    fireEvent.click(screen.getByRole('button', { name: 'Edit: System prompt' }));
    expect(screen.getByLabelText('System prompt')).toHaveValue('Only GIS work.');
  });

  it('saves an edit when focus leaves and skips an unchanged box', async () => {
    const box = await openBox();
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
    const box = await openBox();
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
    const edit = await renderRow();
    // With the box closed too: the file on disk is not what the agent uses.
    expect(screen.getByRole('status')).toHaveTextContent('native-system-prompt.md is unreadable');
    fireEvent.click(edit);
    const box = screen.getByLabelText('System prompt');
    expect(box).toHaveValue('default prompt');
    fireEvent.change(box, { target: { value: '' } });
    fireEvent.blur(box);
    expect(await screen.findByRole('alert')).toHaveTextContent('The system prompt is empty.');
  });
});
