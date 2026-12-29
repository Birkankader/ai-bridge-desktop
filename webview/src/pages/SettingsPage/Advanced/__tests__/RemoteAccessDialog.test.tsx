import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  subscribe: vi.fn(() => () => {}),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

const confirmAnswer = vi.hoisted(() => ({ value: true, asked: 0, title: '' }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({
  useConfirmDialog: () => ({
    confirm: async ({ title }: { title: string }) => {
      confirmAnswer.asked++;
      confirmAnswer.title = title;
      return confirmAnswer.value;
    },
    confirmDialog: null,
  }),
}));

import { RemoteAccessDialog } from '../RemoteAccessDialog';
import { chooseValue } from '@/components/Select/__tests__/choose';

const OFF = {
  enabled: false,
  address: '127.0.0.1',
  port: 47830,
  hostName: null,
  listening: null,
  addresses: [
    { address: '127.0.0.1', kind: 'loopback' },
    { address: '192.168.1.5', kind: 'private' },
  ],
  devices: [],
  pairingExpiresAt: null,
  notice: null,
};
const ON = { ...OFF, enabled: true, listening: '127.0.0.1:47830' };

function answerWith(view: unknown) {
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.CREATE_REMOTE_PAIRING_CODE) return { code: 'ABCD-EFGH', expiresAt: Date.now() + 300_000 };
    return view;
  });
}

async function renderDialog() {
  let rendered!: ReturnType<typeof render>;
  await act(async () => {
    rendered = render(<RemoteAccessDialog onClose={() => {}} />);
  });
  return rendered;
}

beforeEach(() => {
  bridge.send.mockReset();
  confirmAnswer.value = true;
  confirmAnswer.asked = 0;
});

describe('RemoteAccessDialog', () => {
  // E6: an emptied port field was saved as 0, so the system picked another port at every start.
  it('keeps the port when its field is emptied', async () => {
    answerWith(OFF);
    await renderDialog();
    const field = screen.getByDisplayValue('47830');
    await act(async () => {
      fireEvent.change(field, { target: { value: '' } });
      fireEvent.blur(field);
    });
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_REMOTE_ACCESS, expect.anything());
    expect((field as HTMLInputElement).value).toBe('47830');
  });

  it('says what it exposes before anything is on', async () => {
    answerWith(OFF);
    await renderDialog();
    const note = screen.getByRole('note').textContent ?? '';
    expect(note).toMatch(/running commands on this computer/);
    expect(note).toMatch(/not encrypted/);
    expect(note).toMatch(/Tailscale/);
    expect(screen.getByRole('switch', { name: 'Let other devices connect' }).getAttribute('aria-checked')).toBe('false');
  });

  it('turning it on at the computer’s own address asks nothing further', async () => {
    answerWith(OFF);
    await renderDialog();
    answerWith(ON);
    await act(async () => {
      fireEvent.click(screen.getByRole('switch', { name: 'Let other devices connect' }));
    });
    expect(confirmAnswer.asked).toBe(0);
    expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_REMOTE_ACCESS, { enabled: true });
    expect(screen.getByText('http://127.0.0.1:47830')).toBeTruthy();
  });

  it('says when the address opens only on this computer, and what to choose for a phone', async () => {
    const note = /opens only on this computer.*local network or Tailscale address/;
    answerWith(ON);
    const { unmount } = await renderDialog();
    expect(screen.getByText(note)).toBeTruthy();
    unmount();

    // Reached through a name, as with `tailscale serve`: the computer's own address is right there.
    answerWith({ ...ON, hostName: 'my-computer.tailnet.example.com' });
    const named = await renderDialog();
    expect(screen.getByText('http://my-computer.tailnet.example.com')).toBeTruthy();
    expect(screen.queryByText(note)).toBeNull();
    named.unmount();

    answerWith({ ...ON, address: '192.168.1.5', listening: '192.168.1.5:47830' });
    await renderDialog();
    expect(screen.getByText('http://192.168.1.5:47830')).toBeTruthy();
    expect(screen.queryByText(note)).toBeNull();
  });

  it('a network address takes a second yes, and a no changes nothing', async () => {
    answerWith(ON);
    await renderDialog();
    confirmAnswer.value = false;
    chooseValue(screen.getByRole('combobox'), '192.168.1.5');
    await act(async () => {});
    expect(confirmAnswer.asked).toBe(1);
    expect(confirmAnswer.title).toBe('Let devices connect at 192.168.1.5?');
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_REMOTE_ACCESS, expect.anything());

    confirmAnswer.value = true;
    chooseValue(screen.getByRole('combobox'), '192.168.1.5');
    await act(async () => {});
    expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_REMOTE_ACCESS, { address: '192.168.1.5' });
  });

  it('shows the code once it is created, and only while it is on', async () => {
    answerWith(OFF);
    await renderDialog();
    const create = screen.getByRole('button', { name: /pairing code/i }) as HTMLButtonElement;
    expect(create.disabled).toBe(true);
    answerWith(ON);
    await act(async () => {
      fireEvent.click(screen.getByRole('switch', { name: 'Let other devices connect' }));
    });
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /pairing code/i }));
    });
    expect(screen.getByText('ABCD-EFGH')).toBeTruthy();
  });

  it('makes a code that hides file contents unless that is turned off, and drops a code made for the other choice', async () => {
    answerWith(ON);
    await renderDialog();
    const create = () => act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /pairing code/i }));
    });
    const hide = screen.getByRole('switch', { name: 'Hide file contents from this device' });
    expect(hide.getAttribute('aria-checked')).toBe('true');
    await create();
    expect(bridge.send).toHaveBeenLastCalledWith(MessageType.CREATE_REMOTE_PAIRING_CODE, { contentHidden: true });
    await act(async () => {
      fireEvent.click(hide);
    });
    expect(screen.queryByText('ABCD-EFGH')).toBeNull();
    await create();
    expect(bridge.send).toHaveBeenLastCalledWith(MessageType.CREATE_REMOTE_PAIRING_CODE, { contentHidden: false });
  });

  it('says of each device what it sees', async () => {
    const device = { createdAt: 1, lastUsedAt: null };
    answerWith({ ...ON, devices: [
      { ...device, id: 'd1', name: 'iPhone', contentHidden: true },
      { ...device, id: 'd2', name: 'Laptop', contentHidden: false },
    ] });
    await renderDialog();
    expect(screen.getByText(/File contents hidden/)).toBeTruthy();
    expect(screen.getByText(/Sees everything/)).toBeTruthy();
  });

  it('lists devices and removes one after asking', async () => {
    const withDevice = {
      ...ON,
      devices: [{ id: 'd1', name: 'iPhone', createdAt: 1, lastUsedAt: null }],
    };
    answerWith(withDevice);
    await renderDialog();
    expect(screen.getByText('iPhone')).toBeTruthy();
    answerWith(ON);
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /remove/i }));
    });
    expect(confirmAnswer.asked).toBe(1);
    expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_REMOTE_DEVICE, { id: 'd1' });
    expect(screen.queryByText('iPhone')).toBeNull();
  });
});
