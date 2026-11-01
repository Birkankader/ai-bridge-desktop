import { describe, expect, it, vi, beforeEach } from 'vitest';
import { renderHook } from '@testing-library/react';

const adapter = {
  setWindowTheme: vi.fn(),
  setTaskbarState: vi.fn(),
};
let dark = false;

vi.mock('@/adapters', () => ({ getAdapter: () => adapter }));
vi.mock('../useBridgeConnected', () => ({ useBridgeConnected: () => true }));
vi.mock('@/contexts/ThemeContext', () => ({
  useThemeContext: () => ({ isDark: dark }),
}));

import { useWindowTheme } from '../useWindowTheme';
import { useTaskbarState } from '../useTaskbarState';

beforeEach(() => {
  dark = false;
  vi.clearAllMocks();
});

describe('the theme reaches the window', () => {
  it('sends the palette at start and again when the theme changes', () => {
    const view = renderHook(() => useWindowTheme());
    expect(adapter.setWindowTheme).toHaveBeenLastCalledWith('light');
    dark = true;
    view.rerender();
    expect(adapter.setWindowTheme).toHaveBeenLastCalledWith('dark');
  });
});

describe('the taskbar follows a turn', () => {
  it('shows progress without attention at first, then asks for the user when waiting, and when it finishes', () => {
    const view = renderHook(({ running, waiting }) => useTaskbarState(running, waiting), {
      initialProps: { running: true, waiting: false },
    });
    expect(adapter.setTaskbarState).toHaveBeenLastCalledWith(true, false);

    view.rerender({ running: true, waiting: true });
    expect(adapter.setTaskbarState).toHaveBeenLastCalledWith(true, true);

    // The answer came: still running, no new call to the user.
    view.rerender({ running: true, waiting: false });
    expect(adapter.setTaskbarState).toHaveBeenLastCalledWith(true, false);

    // The turn stopped: progress cleared and the user asked to look.
    view.rerender({ running: false, waiting: false });
    expect(adapter.setTaskbarState).toHaveBeenLastCalledWith(false, true);
  });
});
