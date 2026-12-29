import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(async () => ({})), sendRaw: vi.fn(), subscribe: () => () => {} }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: {} }) }));
vi.mock('@/contexts/ThemeContext', () => ({ useThemeContext: () => ({ isDark: false }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/p' }) }));
vi.mock('../XtermView', () => ({ default: () => <div /> }));

import { setRemoteContentHidden } from '@/api/bridge/remoteContent';
import { TerminalPanel } from '../TerminalPanel';
import { resetPanelLayout, setPanelOpen } from '../panelState';

beforeEach(() => {
  resetPanelLayout();
  bridge.send.mockClear();
});
afterEach(() => {
  cleanup();
  act(() => setRemoteContentHidden(false));
});

it('asks for no shell on a device that does not see file contents, and says why', async () => {
  setRemoteContentHidden(true);
  render(<TerminalPanel />);
  await act(async () => setPanelOpen('terminal', true));
  expect(screen.getByText(/the terminal works only on the computer/)).toBeTruthy();
  expect(bridge.send).not.toHaveBeenCalled();
});

it('starts one in a window', async () => {
  render(<TerminalPanel />);
  await act(async () => setPanelOpen('terminal', true));
  expect(bridge.send).toHaveBeenCalledWith(MessageType.TERMINAL_OPEN, expect.anything());
});
