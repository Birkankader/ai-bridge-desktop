import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

const page = vi.hoisted(() => ({ remote: false }));
vi.mock('@/config/environment', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/config/environment')>()),
  isRemotePage: () => page.remote,
}));

import { AibCommandRow } from '../AibCommandRow';

const OFF = { available: true, installed: false, location: 'C:\\AI Bridge\\bin', folderMissingFromPath: false };
const ON = { ...OFF, installed: true };

async function renderRow() {
  await act(async () => {
    render(<AibCommandRow />);
  });
}

beforeEach(() => {
  bridge.send.mockReset();
  page.remote = false;
});

describe('AibCommandRow', () => {
  it('installs the command and says where it is', async () => {
    bridge.send.mockImplementation(async (type: string) => (type === MessageType.INSTALL_AIB_COMMAND ? ON : OFF));
    await renderRow();

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Install in PATH' }));
    });

    expect(bridge.send).toHaveBeenCalledWith(MessageType.INSTALL_AIB_COMMAND, {});
    expect(screen.getByRole('button', { name: 'Remove from PATH' })).toBeTruthy();
    expect(screen.getByText(/On PATH from C:\\AI Bridge\\bin/)).toBeTruthy();
  });

  it('removes it again', async () => {
    bridge.send.mockImplementation(async (type: string) => (type === MessageType.UNINSTALL_AIB_COMMAND ? OFF : ON));
    await renderRow();

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Remove from PATH' }));
    });

    expect(bridge.send).toHaveBeenCalledWith(MessageType.UNINSTALL_AIB_COMMAND, {});
    expect(screen.getByRole('button', { name: 'Install in PATH' })).toBeTruthy();
  });

  it('shows why an install failed and keeps the state it had', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.INSTALL_AIB_COMMAND) throw new Error('Could not change your PATH (denied).');
      return OFF;
    });
    await renderRow();

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Install in PATH' }));
    });

    expect(screen.getByRole('alert').textContent).toBe('Could not change your PATH (denied).');
    expect(screen.getByRole('button', { name: 'Install in PATH' })).toBeTruthy();
  });

  it('says when the link is made but its folder is not on PATH', async () => {
    bridge.send.mockResolvedValue({ ...ON, location: '/home/me/.local/bin/aib', folderMissingFromPath: true });
    await renderRow();

    expect(screen.getByText(/its folder is not on PATH/)).toBeTruthy();
  });

  it('cannot be installed from a build without it', async () => {
    bridge.send.mockResolvedValue({ ...OFF, available: false, location: null });
    await renderRow();

    expect((screen.getByRole('button', { name: 'Install in PATH' }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText('This build has no aib command.')).toBeTruthy();
  });

  it('is changed only on the computer: a paired device asks nothing', async () => {
    page.remote = true;
    await renderRow();

    expect(bridge.send).not.toHaveBeenCalled();
    expect((screen.getByRole('button') as HTMLButtonElement).disabled).toBe(true);
  });
});
