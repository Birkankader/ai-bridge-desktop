import { describe, expect, it, vi } from 'vitest';
import { act, render, screen, waitFor, fireEvent } from '@testing-library/react';
import { MessageType } from '@/shared';
import { NATIVE_SETUP_CLOSED_EVENT, OPEN_NATIVE_SETUP_EVENT } from '@/utils/openNativeSetup';
import { OPEN_SETTINGS_EVENT } from '@/utils/openSettingsAt';

const setWorkingDirectory = vi.fn();
const send = vi.fn().mockResolvedValue({ hasApiKey: false, endpoint: '', model: '' });

vi.mock('@/i18n', () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));
vi.mock('@/contexts', () => ({ useWorkingDir: () => ({ setWorkingDirectory }) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => null }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, isConnected: true, subscribe: () => () => {} }),
}));
vi.mock('@/hooks/useStaticDocumentTitle', () => ({ useStaticDocumentTitle: () => {} }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({
    projects: [], setProjects: vi.fn(), homeDir: null, favoritePaths: [], setFavoritePaths: vi.fn(),
    projectMeta: [], setProjectMeta: vi.fn(), isLoading: false, loadFailed: false,
  }),
  metaFor: () => undefined,
  displayNameOf: (project: { name: string }) => project.name,
}));

import { ProjectSelectorPage } from '../index';

describe('the first run screen', () => {
  it('names the product, says what it does, offers a folder and, with no built-in agent, its setup', async () => {
    render(<ProjectSelectorPage />);
    expect(screen.getByRole('heading', { name: 'AI Bridge' })).toBeInTheDocument();
    expect(screen.getByText('firstRun.lead')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'shell:rail.openFolder' })).toBeInTheDocument();
    // Asked the host whether the built-in agent is connected.
    expect(send).toHaveBeenCalledWith(MessageType.GET_NATIVE_PROVIDER, {});
    expect(await screen.findByRole('button', { name: 'firstRun.connect.action' })).toBeInTheDocument();
  });

  it('opens a chat in the returned directory without asking for a folder', async () => {
    render(<ProjectSelectorPage />);
    send.mockResolvedValueOnce({ path: '/home/me/AI Bridge Chats' });
    fireEvent.click(screen.getByRole('button', { name: 'common:chatWithoutFolder' }));
    await waitFor(() => expect(setWorkingDirectory).toHaveBeenCalledWith('/home/me/AI Bridge Chats', { replace: false }));
    expect(send).toHaveBeenCalledWith(MessageType.OPEN_CHAT_WITHOUT_FOLDER, {});
    expect(send).not.toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, expect.anything(), expect.anything());
  });

  it('leaves the second step out once the agent has a connection', async () => {
    send.mockResolvedValueOnce({ hasApiKey: true, endpoint: 'https://example.com', model: 'model' });
    render(<ProjectSelectorPage />);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.GET_NATIVE_PROVIDER, {}));
    expect(screen.queryByRole('button', { name: 'firstRun.connect.action' })).toBeNull();
  });
});

describe('the setup card of the first run screen', () => {
  it('opens the setup dialog over this screen instead of Settings', async () => {
    const opened = vi.fn();
    const settings = vi.fn();
    window.addEventListener(OPEN_NATIVE_SETUP_EVENT, opened);
    window.addEventListener(OPEN_SETTINGS_EVENT, settings);
    try {
      render(<ProjectSelectorPage />);
      fireEvent.click(await screen.findByRole('button', { name: 'firstRun.connect.action' }));
    } finally {
      window.removeEventListener(OPEN_NATIVE_SETUP_EVENT, opened);
      window.removeEventListener(OPEN_SETTINGS_EVENT, settings);
    }
    expect(opened).toHaveBeenCalledTimes(1);
    expect(settings).not.toHaveBeenCalled();
  });

  it('asks again once the dialog has closed, and drops the card when the agent is connected', async () => {
    render(<ProjectSelectorPage />);
    await screen.findByRole('button', { name: 'firstRun.connect.action' });
    send.mockResolvedValueOnce({ hasApiKey: true, endpoint: 'https://example.com', model: 'model' });
    act(() => { window.dispatchEvent(new CustomEvent(NATIVE_SETUP_CLOSED_EVENT)); });
    await waitFor(() => expect(screen.queryByRole('button', { name: 'firstRun.connect.action' })).toBeNull());
  });
});
