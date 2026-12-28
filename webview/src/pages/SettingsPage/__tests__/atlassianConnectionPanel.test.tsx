import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type AtlassianConnections } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import shell from '@/i18n/locales/en/shell.json';
import { JiraConnectionPanel, BitbucketConnectionPanel, ConfluenceConnectionPanel } from '../Integrations/AtlassianConnectionPanel';

const { send, useProjectsList } = vi.hoisted(() => ({ send: vi.fn(), useProjectsList: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));
vi.mock('@/hooks/useProjectsList', async (original) => ({
  ...(await original<typeof import('@/hooks/useProjectsList')>()), useProjectsList,
}));

const empty: AtlassianConnections = {
  jira: { url: null, hasToken: false, jql: null, boardId: null },
  bitbucket: { url: null, hasToken: false },
  confluence: { url: null, hasToken: false },
  tokenLocation: 'windows_credential_manager',
  notice: null,
};

function renderPanel(panel: JSX.Element) {
  const client = createTestQueryClient();
  return render(panel, { wrapper: makeQueryWrapper(client) });
}

beforeEach(() => {
  send.mockReset();
  useProjectsList.mockReset();
});

describe('Jira, Bitbucket and Confluence connections', () => {
  it('connects Confluence like the others, for the changelogs', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.TEST_ATLASSIAN_CONNECTION) return { product: 'confluence', status: 'ok', server: null, user: { displayName: 'Jane Doe' } };
      return { ...empty, confluence: { url: 'https://confluence.example.com', hasToken: true } };
    });
    renderPanel(<ConfluenceConnectionPanel />);
    await waitFor(() => expect(screen.getByLabelText('Confluence address')).toHaveValue('https://confluence.example.com'));
    expect(screen.getByText(`Your Confluence Data Center server, where the changelogs on the ${shell.rail.board} page are sent.`)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));
    expect(await screen.findByText('Connected as Jane Doe')).toBeInTheDocument();
    expect(send).toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, { product: 'confluence' });
  });

  it('says that a token saved for the old server is not sent to the one the office gave', async () => {
    send.mockResolvedValue({ ...empty, jira: { ...empty.jira, url: 'https://jira2.example.com', tokenForAnotherServer: true } });
    renderPanel(<JiraConnectionPanel />);
    expect(await screen.findByText(/Your saved token belongs to the old server/)).toBeInTheDocument();
  });

  it('saves the address on blur and the token write-only, then tests on request', async () => {
    let view: AtlassianConnections = empty;
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.UPDATE_ATLASSIAN_CONNECTION) {
        view = { ...view, jira: { ...view.jira, url: (payload?.url as string).replace(/\/$/, '') } };
        return view;
      }
      if (type === MessageType.SET_ATLASSIAN_TOKEN) {
        view = { ...view, jira: { ...view.jira, hasToken: payload?.token !== null } };
        return view;
      }
      if (type === MessageType.TEST_ATLASSIAN_CONNECTION) {
        return {
          product: 'jira', status: 'ok',
          server: { version: '9.12.4', deploymentType: 'Server' },
          user: { name: 'jdoe', displayName: 'Jane Doe' },
        };
      }
      return view;
    });
    renderPanel(<JiraConnectionPanel />);
    const address = await screen.findByLabelText('Jira address');
    await waitFor(() => expect(address).toBeEnabled());
    // The page is named as the rail names it.
    expect(screen.getByText(`Your Jira Data Center server, for the Jira issues on the ${shell.rail.board} page.`)).toBeInTheDocument();
    expect(screen.getByText("The server's address, with its path if it has one, such as /jira.")).toBeInTheDocument();
    // Beside the token it tests, saying what it asks; nothing to test without an address and a token.
    const test = screen.getByRole('button', { name: 'Test connection' });
    expect(screen.getByLabelText('Jira personal access token').parentElement).toContainElement(test);
    expect(test).toHaveAttribute('title', 'Asks Jira who the token belongs to.');
    expect(test).toBeDisabled();

    fireEvent.change(address, { target: { value: ' https://jira.example.com/ ' } });
    fireEvent.blur(address);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.UPDATE_ATLASSIAN_CONNECTION, { product: 'jira', url: 'https://jira.example.com/' }));

    const token = screen.getByLabelText('Jira personal access token');
    fireEvent.change(token, { target: { value: 'pat-secret' } });
    fireEvent.blur(token);
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.SET_ATLASSIAN_TOKEN, { product: 'jira', token: 'pat-secret' }));
    // The field is cleared at once and never shows the stored token.
    await waitFor(() => expect(screen.getByLabelText('Jira personal access token')).toHaveValue(''));
    expect(screen.getByPlaceholderText('Token saved. Type to replace it')).toBeInTheDocument();
    expect(screen.getByText('Stored in Windows Credential Manager')).toBeInTheDocument();

    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, { product: 'jira' });
    expect(await screen.findByText('Connected as Jane Doe · Jira 9.12.4')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.SET_ATLASSIAN_TOKEN, { product: 'jira', token: null }));
  });

  it('tests a pasted token with the one click that also saves it', async () => {
    const url = 'https://jira.example.com';
    const without: AtlassianConnections = { ...empty, jira: { ...empty.jira, url } };
    let answerSave!: (view: AtlassianConnections) => void;
    send.mockImplementation((type: string) => {
      if (type === MessageType.SET_ATLASSIAN_TOKEN) return new Promise(resolve => { answerSave = resolve; });
      if (type === MessageType.TEST_ATLASSIAN_CONNECTION) return Promise.resolve({ product: 'jira', status: 'ok', server: null, user: null });
      return Promise.resolve(without);
    });
    renderPanel(<JiraConnectionPanel />);
    await waitFor(() => expect(screen.getByLabelText('Jira address')).toHaveValue(url));
    const token = screen.getByLabelText('Jira personal access token');
    const test = screen.getByRole('button', { name: 'Test connection' });
    expect(test).toBeDisabled();
    fireEvent.change(token, { target: { value: 'pat-secret' } });
    expect(test).toBeEnabled();
    // The press takes the focus from the field, which saves, and then lands on the button.
    fireEvent.blur(token);
    fireEvent.click(test);
    await act(async () => {});
    expect(send).not.toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, expect.anything());
    await act(async () => { answerSave({ ...without, jira: { ...without.jira, hasToken: true } }); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, { product: 'jira' });
    expect(await screen.findByText('Connected')).toBeInTheDocument();
  });

  it('keeps the next field open while a save is under way, and tests nothing that was not saved', async () => {
    let failSave!: (error: Error) => void;
    send.mockImplementation((type: string) => (type === MessageType.UPDATE_ATLASSIAN_CONNECTION
      ? new Promise((_, reject) => { failSave = reject; })
      : Promise.resolve({ ...empty, jira: { ...empty.jira, url: 'https://jira.example.com', hasToken: true } })));
    renderPanel(<JiraConnectionPanel />);
    const address = screen.getByLabelText('Jira address');
    await waitFor(() => expect(address).toHaveValue('https://jira.example.com'));
    fireEvent.change(address, { target: { value: 'jira' } });
    fireEvent.blur(address);
    // A field that closed here would lose the focus the Tab key has just given it.
    expect(screen.getByLabelText('Jira personal access token')).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));
    await act(async () => { failSave(new Error('That is not an address.')); });
    expect(screen.getByRole('alert')).toHaveTextContent('That is not an address.');
    expect(send).not.toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, expect.anything());

    // The next press tries the address in the field again; a result for the stored one would mislead.
    fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));
    await act(async () => { failSave(new Error('Still not an address.')); });
    expect(screen.getByRole('alert')).toHaveTextContent('Still not an address.');
    expect(send).not.toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, expect.anything());

    // With the stored address back in the field there is nothing to save, and the test runs.
    fireEvent.change(address, { target: { value: 'https://jira.example.com' } });
    fireEvent.blur(address);
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(send).toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, { product: 'jira' });
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('keeps what is wrong with the address while a token is saved, and does not test the stored one in its place', async () => {
    const stored: AtlassianConnections = { ...empty, jira: { ...empty.jira, url: 'https://jira.example.com' } };
    let answerToken!: (view: AtlassianConnections) => void;
    send.mockImplementation((type: string) => {
      if (type === MessageType.UPDATE_ATLASSIAN_CONNECTION) return Promise.reject(new Error('That is not an address.'));
      if (type === MessageType.SET_ATLASSIAN_TOKEN) return new Promise(resolve => { answerToken = resolve; });
      return Promise.resolve(stored);
    });
    renderPanel(<JiraConnectionPanel />);
    const address = screen.getByLabelText('Jira address');
    await waitFor(() => expect(address).toHaveValue('https://jira.example.com'));
    fireEvent.change(address, { target: { value: 'jira' } });
    fireEvent.blur(address);
    expect(await screen.findByRole('alert')).toHaveTextContent('That is not an address.');

    const token = screen.getByLabelText('Jira personal access token');
    fireEvent.change(token, { target: { value: 'pat-secret' } });
    fireEvent.blur(token);
    expect(address).toHaveValue('jira');
    expect(screen.getByRole('alert')).toHaveTextContent('That is not an address.');

    fireEvent.click(screen.getByRole('button', { name: 'Test connection' }));
    await act(async () => { answerToken({ ...stored, jira: { ...stored.jira, hasToken: true } }); });
    expect(screen.getByRole('alert')).toHaveTextContent('That is not an address.');
    expect(send).not.toHaveBeenCalledWith(MessageType.TEST_ATLASSIAN_CONNECTION, expect.anything());

    // Typed back to the stored one, there is nothing wrong with it.
    fireEvent.change(address, { target: { value: 'https://jira.example.com' } });
    fireEvent.blur(address);
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('stays ready to test until the last of two saves is over', async () => {
    const answers: Record<string, (view: AtlassianConnections) => void> = {};
    send.mockImplementation((type: string) => (type === MessageType.GET_ATLASSIAN_CONNECTIONS
      ? Promise.resolve(empty) : new Promise(resolve => { answers[type] = resolve; })));
    renderPanel(<JiraConnectionPanel />);
    const address = screen.getByLabelText('Jira address');
    await waitFor(() => expect(address).toBeEnabled());
    fireEvent.change(address, { target: { value: 'https://jira.example.com' } });
    fireEvent.blur(address);
    const token = screen.getByLabelText('Jira personal access token');
    fireEvent.change(token, { target: { value: 'pat-secret' } });
    fireEvent.blur(token);

    // The address is saved while the token is not yet: the press on its way to the button must not be lost.
    const withAddress = { ...empty, jira: { ...empty.jira, url: 'https://jira.example.com' } };
    const test = screen.getByRole('button', { name: 'Test connection' });
    expect(test).toBeDisabled();
    await act(async () => { answers[MessageType.UPDATE_ATLASSIAN_CONNECTION](withAddress); });
    await waitFor(() => expect(test).toBeEnabled());
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled();
    await act(async () => { answers[MessageType.SET_ATLASSIAN_TOKEN]({ ...withAddress, jira: { ...withAddress.jira, hasToken: true } }); });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Clear' })).toBeEnabled());
    expect(test).toBeEnabled();
  });

  it("shows the server's refusal in words", async () => {
    const view = { ...empty, bitbucket: { url: 'https://bitbucket.example.com', hasToken: true } };
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.TEST_ATLASSIAN_CONNECTION) {
        throw new Error('Bitbucket refused the token (401). Make a new personal access token and paste it again.');
      }
      return view;
    });
    renderPanel(<BitbucketConnectionPanel />);
    const address = await screen.findByLabelText('Bitbucket address');
    await waitFor(() => expect(address).toHaveValue('https://bitbucket.example.com'));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Test connection' })); });
    expect(await screen.findByText(/refused the token \(401\)/)).toBeInTheDocument();
  });

  it('does not save an unchanged address', async () => {
    const view = { ...empty, jira: { url: 'https://jira.example.com', hasToken: false, jql: null, boardId: null } };
    send.mockResolvedValue(view);
    renderPanel(<JiraConnectionPanel />);
    const address = await screen.findByLabelText('Jira address');
    await waitFor(() => expect(address).toHaveValue('https://jira.example.com'));
    fireEvent.blur(address);
    expect(send).not.toHaveBeenCalledWith(MessageType.UPDATE_ATLASSIAN_CONNECTION, expect.anything());
  });
});

describe("the Bitbucket box's own rows", () => {
  const connected: AtlassianConnections = {
    ...empty, bitbucket: { url: 'https://bitbucket.example.com', hasToken: true },
  };
  const project = (name: string) => ({ name, path: `D:/work/${name}`, sessionCount: 0, lastModified: '', createdAt: '' });

  it('turns the reviews the app starts by itself off and on', async () => {
    let view = connected;
    send.mockImplementation(async (type: string, payload?: { enabled: boolean }) => {
      if (type === MessageType.SET_BITBUCKET_AUTO_REVIEW) {
        view = { ...view, bitbucket: { ...view.bitbucket, autoReview: payload!.enabled } };
      }
      return view;
    });
    renderPanel(<BitbucketConnectionPanel />);
    // On unless the user turned it off, and what it costs is said beside it.
    const toggle = await screen.findByRole('switch', { name: 'Review pull requests by itself' });
    expect(toggle).toBeChecked();
    expect(screen.getByText(/goes to your model provider; each review uses tokens/)).toBeInTheDocument();
    fireEvent.click(toggle);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_AUTO_REVIEW, { enabled: false }));
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle).not.toBeChecked();
  });

  it('has neither row before there is an address, and Jira never has them', async () => {
    send.mockResolvedValue(empty);
    const { unmount } = renderPanel(<BitbucketConnectionPanel />);
    await waitFor(() => expect(screen.getByLabelText('Bitbucket address')).toBeEnabled());
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Projects with a clone' })).toBeNull();
    unmount();

    send.mockResolvedValue({ ...connected, jira: { ...empty.jira, url: 'https://jira.example.com' } });
    renderPanel(<JiraConnectionPanel />);
    await waitFor(() => expect(screen.getByLabelText('Jira address')).toHaveValue('https://jira.example.com'));
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Projects with a clone' })).toBeNull();
  });

  it('lists only the projects that are clones, and looks once the line is opened', async () => {
    useProjectsList.mockReturnValue({
      projects: [project('api'), project('notes'), project('web')], projectMeta: [], isLoading: false, loadFailed: false,
    });
    send.mockImplementation(async (type: string, payload?: { workingDir: string }) => {
      if (type !== MessageType.GET_BITBUCKET_REPOSITORY) return connected;
      if (payload?.workingDir === 'D:/work/api') return { repository: { projectKey: 'PRJ', slug: 'api', remote: 'origin' } };
      if (payload?.workingDir === 'D:/work/web') {
        return { repository: { projectKey: 'PRJ', slug: 'web', remote: 'origin' }, error: 'The token cannot read it (403).' };
      }
      return { repository: null };
    });
    renderPanel(<BitbucketConnectionPanel />);
    const line = await screen.findByRole('button', { name: 'Projects with a clone' });
    expect(line).toHaveAttribute('aria-expanded', 'false');
    expect(useProjectsList).not.toHaveBeenCalled();
    expect(send).not.toHaveBeenCalledWith(MessageType.GET_BITBUCKET_REPOSITORY, expect.anything());

    fireEvent.click(line);
    expect(await screen.findByText('PRJ/api')).toBeInTheDocument();
    expect(await screen.findByText('The token cannot read it (403).')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText('Looking…')).toBeNull());
    expect(screen.getByText('api')).toHaveAttribute('title', 'D:/work/api');
    expect(screen.queryByText('notes')).toBeNull();
    expect(screen.queryByText(/None of your projects/)).toBeNull();
  });

  it('says when no project is a clone, and which folders it could not check', async () => {
    useProjectsList.mockReturnValue({
      projects: [project('plain'), project('slow')], projectMeta: [], isLoading: false, loadFailed: false,
    });
    send.mockImplementation(async (type: string, payload?: { workingDir: string }) => {
      if (type !== MessageType.GET_BITBUCKET_REPOSITORY) return connected;
      // A folder without Git is answered with git's refusal: it is no clone, and nothing failed.
      throw new Error(payload?.workingDir === 'D:/work/plain'
        ? 'Could not read the git remotes of this folder: fatal: not a git repository (or any of the parent directories): .git'
        : 'Could not read the git remotes of this folder: it took too long');
    });
    renderPanel(<BitbucketConnectionPanel />);
    fireEvent.click(await screen.findByRole('button', { name: 'Projects with a clone' }));
    expect(await screen.findByText('None of your projects has a git remote on this server.')).toBeInTheDocument();
    expect(screen.getByText('1 folder could not be checked.')).toHaveAttribute(
      'title', 'slow: Could not read the git remotes of this folder: it took too long');
  });
});
