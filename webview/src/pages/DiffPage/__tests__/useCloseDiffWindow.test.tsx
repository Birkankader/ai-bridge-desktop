import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';
import { act, renderHook } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { MessageType } from '@/shared';
import { _resetRuntimeCache } from '@/config/environment';

const sendRaw = vi.fn();
vi.mock('@/api/bridge/Bridge', () => ({
  getBridge: () => ({ sendRaw }),
}));

import { useCloseDiffWindow } from '../useCloseDiffWindow';

type Markers = { __TAURI_INTERNALS__?: unknown };
const markers = () => window as unknown as Markers;

let pathname = '';
function Probe() {
  pathname = useLocation().pathname;
  return null;
}

const wrapper = ({ children }: { children: ReactNode }) => (
  <MemoryRouter initialEntries={['/diff/toolu_abc']}>
    <Probe />
    <Routes>
      <Route path="/diff/:tool_use_id" element={<>{children}</>} />
      <Route path="*" element={null} />
    </Routes>
  </MemoryRouter>
);

function clear(): void {
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
}

beforeEach(() => {
  sendRaw.mockReset().mockReturnValue(true);
  pathname = '';
  clear();
  markers().__TAURI_INTERNALS__ = {};
  _resetRuntimeCache();
});

afterEach(() => {
  clear();
  vi.restoreAllMocks();
});

describe('useCloseDiffWindow', () => {
  it('asks the host to close the window, naming the tool call, and never closes it itself', () => {
    const windowClose = vi.spyOn(window, 'close').mockImplementation(() => {});
    const { result } = renderHook(() => useCloseDiffWindow(), { wrapper });

    act(() => result.current());

    expect(sendRaw).toHaveBeenCalledTimes(1);
    expect(sendRaw).toHaveBeenCalledWith({
      type: MessageType.CLOSE_DIFF_TAB,
      payload: { toolUseId: 'toolu_abc' },
      timestamp: expect.any(Number),
    });
    expect(windowClose).not.toHaveBeenCalled();
    expect(pathname).toBe('/diff/toolu_abc');
  });

  it('goes home when the host cannot be reached, rather than leaving a button that does nothing', () => {
    sendRaw.mockReturnValue(false);
    const { result } = renderHook(() => useCloseDiffWindow(), { wrapper });

    act(() => result.current());

    expect(pathname).toBe('/sessions/new');
  });
});
