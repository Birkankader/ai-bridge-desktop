import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const send = vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>();
const subscribe = vi.fn(() => () => undefined);
const bridge = { isConnected: true, send, subscribe };
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { forgetOffice, useOffice } from '../useOffice';

const VIEW = { me: { user: 'me' }, status: { phase: 'connected' } };

beforeEach(() => {
  forgetOffice();
  send.mockReset();
  send.mockResolvedValue(VIEW);
});

async function office() {
  const hook = renderHook(() => useOffice());
  await act(async () => {});
  send.mockClear();
  return hook.result.current;
}

describe('useOffice', () => {
  it('opens a page with the office as the window already has it', async () => {
    const first = renderHook(() => useOffice());
    expect(first.result.current.view).toBeNull();
    await act(async () => {});
    send.mockReturnValue(new Promise(() => undefined));
    expect(renderHook(() => useOffice()).result.current.view).toBe(first.result.current.view);
    expect(first.result.current.view).not.toBeNull();
  });

  it('asks for a desk item as an office server that keeps one of each understands, unless it goes into a copy', async () => {
    const { buy, equip } = await office();
    await act(() => buy('lamp.lava'));
    await act(() => buy('lamp.lava', { slot: 'lamp', place: null }));
    const place = { x: -0.3, z: 0.1, turn: 0 };
    await act(() => buy('lamp.lava', { slot: 'lamp.2', place }));
    await act(() => equip('lamp', 'lamp.lava'));
    await act(() => equip('lamp.2', 'lamp.lava', place));
    await act(() => equip('lamp.2', null));
    expect(send.mock.calls.map(([, payload]) => payload)).toEqual([
      { item: 'lamp.lava' },
      { item: 'lamp.lava' },
      { item: 'lamp.lava', slot: 'lamp.2', place },
      { slot: 'lamp', item: 'lamp.lava' },
      { slot: 'lamp.2', item: 'lamp.lava', place },
      { slot: 'lamp.2', item: null },
    ]);
    expect(send.mock.calls.map(([type]) => type)).toEqual([
      'BUY_OFFICE_ITEM', 'BUY_OFFICE_ITEM', 'BUY_OFFICE_ITEM', 'EQUIP_OFFICE_ITEM', 'EQUIP_OFFICE_ITEM', 'EQUIP_OFFICE_ITEM',
    ]);
  });

  it('turns a lamp of the office on and off, and passes on why it could not', async () => {
    const { switchRoomItem } = await office();
    send.mockResolvedValueOnce({ ...VIEW, refused: 'carried' });
    const outcomes: unknown[] = [];
    await act(async () => { outcomes.push(await switchRoomItem(4, false)); });
    await act(async () => { outcomes.push(await switchRoomItem(4, true)); });
    expect(send.mock.calls).toEqual([
      ['SWITCH_OFFICE_ROOM_ITEM', { id: 4, on: false }],
      ['SWITCH_OFFICE_ROOM_ITEM', { id: 4, on: true }],
    ]);
    expect(outcomes).toEqual([expect.objectContaining({ refused: 'carried' }), expect.objectContaining({ refused: undefined })]);
  });
});
