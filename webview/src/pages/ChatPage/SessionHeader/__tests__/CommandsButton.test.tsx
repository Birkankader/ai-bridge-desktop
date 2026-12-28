import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';

type Command = { id: string; name: string; command: string };
let own: Command[] = [];
let found: { kind: string; command: string }[] = [];
const send = vi.fn(async (type: string, payload: Record<string, unknown>): Promise<unknown> => {
  if (type === MessageType.GET_PROJECT_COMMANDS) return { status: 'ok', commands: own, found };
  if (type === MessageType.ADD_PROJECT_COMMAND) own = [...own, { id: 'n', name: String(payload.name), command: String(payload.command) }];
  if (type === MessageType.DELETE_PROJECT_COMMAND) own = own.filter(({ id }) => id !== payload.id);
  if (type === MessageType.TERMINAL_OPEN) return { status: 'ok', terminal: { id: 't1', title: 'app' } };
  return { status: 'ok', commands: own };
});
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send }), useBridgeContextOrNull: () => ({ send }) }));

import { resetPanelLayout } from '../../panels/panelState';
import { resetTerminals, takeTerminalOutput } from '../../panels/terminalStore';
import { CommandsButton } from '../CommandsButton';

const button = () => document.querySelector<HTMLElement>('[data-project-commands]')!;
const ran = () => send.mock.calls.filter(([type]) => type === MessageType.TERMINAL_OPEN);

beforeEach(() => {
  own = [];
  found = [{ kind: 'test', command: 'npm run test' }];
  send.mockClear();
  resetTerminals();
  resetPanelLayout();
  render(<CommandsButton workingDir="D:/app" compact={false} />);
});

describe('CommandsButton', () => {
  it('offers what the project suggests, runs nothing before the click and tells how it ended', async () => {
    fireEvent.click(button());
    const item = await screen.findByRole('menuitem', { name: /Test/ });
    expect(item).toHaveTextContent('npm run test');
    expect(ran()).toHaveLength(0);
    fireEvent.click(item);
    await waitFor(() => expect(button()).toHaveTextContent('Tests running'));
    expect(ran()[0][1]).toMatchObject({ workingDir: 'D:/app', command: 'npm run test' });
    act(() => takeTerminalOutput({ terminalId: 't1', data: '', exitCode: 0 }));
    expect(button()).toHaveTextContent('Tests passed');
  });

  it('keeps a failure until the user opens the menu', async () => {
    fireEvent.click(button());
    fireEvent.click(await screen.findByRole('menuitem', { name: /Test/ }));
    await waitFor(() => expect(button()).toHaveTextContent('Tests running'));
    act(() => takeTerminalOutput({ terminalId: 't1', data: '', exitCode: 1 }));
    expect(button()).toHaveTextContent('Tests failed');
    fireEvent.click(button());
    await waitFor(() => expect(button()).toHaveTextContent('Commands'));
  });

  it('adds a command of the user and deletes it', async () => {
    fireEvent.click(button());
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Add a command…' }));
    fireEvent.change(await screen.findByLabelText('Name'), { target: { value: 'Deploy' } });
    fireEvent.change(screen.getByLabelText('Command'), { target: { value: 'make deploy' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(own).toHaveLength(1);
    fireEvent.click(button());
    expect(await screen.findByRole('menuitem', { name: /Deploy/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Add or delete commands…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete Deploy' }));
    await waitFor(() => expect(own).toHaveLength(0));
    expect(ran()).toHaveLength(0);
  });

  it('says so when the commands cannot be read', async () => {
    send.mockResolvedValueOnce({ status: 'error' });
    fireEvent.click(button());
    await waitFor(() => expect(send).toHaveBeenCalledTimes(1));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });
});
