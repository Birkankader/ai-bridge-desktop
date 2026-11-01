import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, waitFor, within } from '@testing-library/react';
import { MessageType, type HarnessStatus } from '@/shared';
import { HarnessStatusSection } from '../index';

const send = vi.fn();
const subscribe = vi.fn(() => () => {});
const updateSetting = vi.fn(async () => {});
let settingsValue: Record<string, unknown>;

vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send, subscribe }) }));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: settingsValue, scopeSettings: settingsValue, updateSetting }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/project' }) }));

const STATUSES: HarnessStatus[] = [
  { harness: 'claude', installed: true, source: 'path', location: '/usr/local/bin/claude', version: '2.1.0', installable: false },
  { harness: 'opencode', installed: false, installable: true },
  { harness: 'deepseek', installed: true, source: 'managed', location: '/home/u/.ai-bridge/harnesses/deepseek/lib/bin.js', version: '0.2.0-rc.2', installable: true },
];

const card = (harness: string) => document.querySelector(`[data-harness="${harness}"]`) as HTMLElement;

beforeEach(() => {
  send.mockReset();
  updateSetting.mockClear();
  settingsValue = { harness: 'deepseek', harnessPaths: {} };
  send.mockImplementation(async (type: string) => (type === MessageType.GET_HARNESS_STATUS ? { status: 'ok', harnesses: STATUSES } : { status: 'ok' }));
});

describe('HarnessStatusSection', () => {
  it('shows the one agent it is given, with its state, version and where it was found', async () => {
    render(<HarnessStatusSection harness="deepseek" />);

    await waitFor(() => expect(within(card('deepseek')).getByText('Ready · 0.2.0-rc.2')).toBeInTheDocument());
    expect(send).toHaveBeenCalledWith(MessageType.GET_HARNESS_STATUS, { workingDir: '/project' }, expect.anything());
    expect(within(card('deepseek')).getByText('In use')).toBeInTheDocument();
    expect(within(card('deepseek')).getByText(/Installed by AI Bridge/)).toBeInTheDocument();
    expect(card('claude')).toBeNull();
  });

  it('leaves Claude Code\'s version and path to its own rows, not twice on the page', async () => {
    render(<HarnessStatusSection harness="claude" />);

    await waitFor(() => expect(within(card('claude')).getByText('Ready')).toBeInTheDocument());
    expect(within(card('claude')).getByText(/Version and path are below/)).toBeInTheDocument();
    expect(within(card('claude')).queryByText(/2\.1\.0/)).toBeNull();
  });

  it('installs a missing harness on click', async () => {
    render(<HarnessStatusSection harness="opencode" />);
    const install = await within(card('opencode')).findByRole('button', { name: 'Install' });
    expect(within(card('opencode')).getByText('Not found')).toBeInTheDocument();

    fireEvent.click(install);

    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.INSTALL_HARNESS, { harness: 'opencode' }));
    expect(within(card('opencode')).getByText(/this can take a few minutes/)).toBeInTheDocument();
  });

  it('saves the location typed for a harness when the field loses focus', async () => {
    render(<HarnessStatusSection harness="deepseek" />);
    const field = await within(card('deepseek')).findByLabelText('Location');

    fireEvent.change(field, { target: { value: ' C:/src/deepseek-harness ' } });
    fireEvent.blur(field);

    await waitFor(() => expect(updateSetting).toHaveBeenCalledWith('harnessPaths', { deepseek: 'C:/src/deepseek-harness' }));
  });
});
