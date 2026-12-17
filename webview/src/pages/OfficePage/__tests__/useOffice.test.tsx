import { act, renderHook } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const send = vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>();
const subscribe = vi.fn(() => () => undefined);
const bridge = { isConnected: true, send, subscribe };
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { useOffice } from '../useOffice';

const VIEW = { me: { user: 'me' }, status: { phase: 'connected' } };

beforeEach(() => {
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
});
