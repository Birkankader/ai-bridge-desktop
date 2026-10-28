import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { act, render, screen, fireEvent } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { MessageType } from '@/shared';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { Route, routeToPath, withWorkingDir } from '@/router/routes';
import { SessionState } from '@/types';

vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const send = vi.fn();
const subscribe = vi.fn(() => () => {});
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, subscribe, isConnected: true }),
}));

vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/repo', rootDir: '/repo' }),
  // The workspaces section of the menu starts "New workspace" from the window's project.
  useWorkingDirOrNull: () => ({ workingDirectory: '/repo', rootDir: '/repo' }),
}));

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: {}, updateSettingWithScope: vi.fn() }),
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ sessionState: SessionState.Idle }),
}));

const navigate = vi.fn();
vi.mock('react-router-dom', async (importOriginal) => ({
  ...(await importOriginal<typeof import('react-router-dom')>()),
  useNavigate: () => navigate,
}));

import { WorkingDirDropdown } from '../index';

/** `send` answers OPEN_FOLDER_DIALOG as given and everything else with an empty reply. */
function answerFolderDialog(answer: () => Promise<unknown>) {
  send.mockImplementation((type: string) =>
    type === MessageType.OPEN_FOLDER_DIALOG ? answer() : Promise.resolve({}),
  );
}

/** Open the menu, then press "add new" — the only path into the native dialog. No dialog is opened here: `send` is a fake. */
async function pressAddNew() {
  render(
    <MemoryRouter>
      <WorkingDirDropdown />
    </MemoryRouter>,
  );
  fireEvent.click(screen.getByRole('button', { name: /sessionHeader\.workingDir\.switchTitle/ }));
  await act(async () => {
    fireEvent.click(screen.getByText('sessionHeader.workingDir.addNew'));
  });
}

describe('WorkingDirDropdown — add working directory', () => {
  beforeEach(() => {
    send.mockReset();
    send.mockResolvedValue({});
    navigate.mockClear();
  });

  afterEach(() => vi.restoreAllMocks());

  it('routes into the picked folder once the dialog answers', async () => {
    answerFolderDialog(() => Promise.resolve({ requestId: 'r', path: '/work/new' }));

    await pressAddNew();

    expect(navigate).toHaveBeenCalledWith(withWorkingDir(routeToPath(Route.NEW_SESSION), '/work/new'));
  });

  it('waits for the dialog with the long dialog timeout', async () => {
    answerFolderDialog(() => Promise.resolve({ path: '/work/new' }));

    await pressAddNew();

    expect(send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, {
      timeout: DIALOG_REQUEST_TIMEOUT_MS,
    });
  });

  // The macOS dialog appends a slash; the sessions index stores the path without one.
  it('strips a trailing slash so the URL matches the stored project path', async () => {
    answerFolderDialog(() => Promise.resolve({ path: '/work/new/' }));

    await pressAddNew();

    expect(navigate).toHaveBeenCalledWith(withWorkingDir(routeToPath(Route.NEW_SESSION), '/work/new'));
  });

  it('closes the menu once it has routed', async () => {
    answerFolderDialog(() => Promise.resolve({ path: '/work/new' }));

    await pressAddNew();

    expect(screen.queryByText('sessionHeader.workingDir.addNew')).toBeNull();
  });

  it('stays put and keeps the menu open when the dialog was cancelled', async () => {
    answerFolderDialog(() => Promise.resolve({ requestId: 'r', path: null }));

    await pressAddNew();

    expect(navigate).not.toHaveBeenCalled();
    expect(screen.getByText('sessionHeader.workingDir.addNew')).toBeTruthy();
  });

  it('survives a failed dialog request without navigating or leaking a rejection', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    answerFolderDialog(() => Promise.reject(new Error('No RPC client connected')));

    await pressAddNew();
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(navigate).not.toHaveBeenCalled();
    expect(consoleError).toHaveBeenCalledWith(
      '[WorkingDirDropdown] Folder dialog failed:',
      expect.objectContaining({ message: 'No RPC client connected' }),
    );
  });
});

describe('WorkingDirDropdown — loading the project list', () => {
  it('disables the refresh button while the list is still being fetched', async () => {
    send.mockImplementation((type: string) =>
      type === MessageType.GET_PROJECTS ? new Promise(() => {}) : Promise.resolve({}),
    );

    render(
      <MemoryRouter>
        <WorkingDirDropdown />
      </MemoryRouter>,
    );
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /sessionHeader.workingDir.switchTitle/ }));
    });

    expect(screen.getByRole('button', { name: 'sessionHeader.workingDir.refreshTitle' })).toBeDisabled();
  });

  beforeEach(() => {
    send.mockReset();
    send.mockResolvedValue({});
    subscribe.mockClear();
  });

  afterEach(() => vi.restoreAllMocks());

  it('stops the spinner and unsubscribes when GET_PROJECTS fails, instead of hanging', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const unsubscribe = vi.fn();
    subscribe.mockReturnValue(unsubscribe);
    send.mockImplementation((type: string) =>
      type === MessageType.GET_PROJECTS ? Promise.reject(new Error('Bridge disconnected')) : Promise.resolve({}),
    );

    render(
      <MemoryRouter>
        <WorkingDirDropdown />
      </MemoryRouter>,
    );
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: /sessionHeader\.workingDir\.switchTitle/ }));
    });

    // The refresh button is disabled while a fetch is in flight. No PROJECTS_LIST
    // will ever arrive for a failed request, so it must not stay that way.
    expect(screen.getByRole('button', { name: 'sessionHeader.workingDir.refreshTitle' })).toBeEnabled();
    expect(unsubscribe).toHaveBeenCalled();
    expect(warn).toHaveBeenCalledWith('[WorkingDirDropdown] GET_PROJECTS failed', expect.any(Error));
    subscribe.mockReturnValue(() => {});
  });
});
