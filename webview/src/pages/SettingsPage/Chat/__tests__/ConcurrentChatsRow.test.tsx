import { act, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

type Handler = (message: { payload?: unknown }) => void;
const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(), isConnected: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));

import { ConcurrentChatsRow } from '../ConcurrentChatsRow';

let push: Handler = () => {};

beforeEach(() => {
  bridge.send.mockReset().mockResolvedValue({ limit: 2, tasks: [] });
  bridge.subscribe.mockReset().mockImplementation((type: MessageType, handler: Handler) => {
    if (type === MessageType.TASK_QUEUE_CHANGED) push = handler;
    return () => {};
  });
});

const select = () => screen.findByRole('combobox', { name: 'Chats working at once' });

describe('how many chats may work at once', () => {
  it('shows the limit the core keeps and saves another one with the drawer\'s message', async () => {
    render(<ConcurrentChatsRow />);
    expect(await select()).toHaveValue('2');
    expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_RUNTIME_TASKS);
    expect(offeredOptions(await select()).map((option) => option.value)).toEqual(Array.from({ length: 16 }, (_, i) => String(i + 1)));

    chooseValue(await select(), '4');
    expect(bridge.send).toHaveBeenCalledWith(MessageType.SET_TASK_CONCURRENCY, { limit: 4 });
    await waitFor(async () => expect(await select()).toHaveValue('4'));
  });

  it('follows a change made in the resources drawer or another window', async () => {
    render(<ConcurrentChatsRow />);
    await select();
    act(() => push({ payload: { limit: 5, tasks: [] } }));
    expect(await select()).toHaveValue('5');
  });

  it('keeps the old limit and says why when a change is refused', async () => {
    render(<ConcurrentChatsRow />);
    bridge.send.mockRejectedValueOnce(new Error('The disk is full'));
    chooseValue(await select(), '4');
    expect(await screen.findByRole('alert')).toHaveTextContent('The disk is full');
    expect(await select()).toHaveValue('2');
  });
});
