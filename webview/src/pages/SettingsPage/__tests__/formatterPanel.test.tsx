import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { FormatterPanel } from '../Model/FormatterPanel';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
const off = { enabled: false, extensions: [] as string[], command: '' };

function renderPanel() {
  render(<FormatterPanel />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
}

beforeEach(() => {
  send.mockReset().mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    if (type === MessageType.UPDATE_NATIVE_FORMATTER) return { ...off, ...payload };
    return off;
  });
});

describe('formatter settings', () => {
  it('is off, and its switch cannot go on until there is something to run', async () => {
    renderPanel();
    const toggle = await screen.findByRole('switch', { name: 'Run a formatter' });
    expect(toggle).toBeDisabled();
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_FORMATTER, expect.anything());
  });

  it('saves a field when focus leaves it, and turns on with what was typed', async () => {
    renderPanel();
    const extensions = await screen.findByLabelText('File extensions');
    await waitFor(() => expect(extensions).not.toBeDisabled());
    fireEvent.change(extensions, { target: { value: '.rs, .ts' } });
    fireEvent.blur(extensions);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_FORMATTER, {
      enabled: false, extensions: ['.rs', '.ts'], command: '',
    }));
    const command = screen.getByLabelText('Command');
    await waitFor(() => expect(command).not.toBeDisabled());
    fireEvent.change(command, { target: { value: 'rustfmt $FILE' } });
    fireEvent.blur(command);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_FORMATTER, {
      enabled: false, extensions: ['.rs', '.ts'], command: 'rustfmt $FILE',
    }));
    const toggle = screen.getByRole('switch', { name: 'Run a formatter' });
    await waitFor(() => expect(toggle).not.toBeDisabled());
    fireEvent.click(toggle);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_FORMATTER, {
      enabled: true, extensions: ['.rs', '.ts'], command: 'rustfmt $FILE',
    }));
  });

  it('shows why the core refused a save, and the notice of a file it could not read', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.UPDATE_NATIVE_FORMATTER) throw new Error('`a b` is not a file extension.');
      return { ...off, notice: 'The formatter settings are not valid, so no formatter runs.' };
    });
    renderPanel();
    expect(await screen.findByText('The formatter settings are not valid, so no formatter runs.')).toBeInTheDocument();
    const extensions = screen.getByLabelText('File extensions');
    await waitFor(() => expect(extensions).not.toBeDisabled());
    fireEvent.change(extensions, { target: { value: 'a b' } });
    fireEvent.blur(extensions);
    expect(await screen.findByRole('alert')).toHaveTextContent('`a b` is not a file extension.');
  });
});
