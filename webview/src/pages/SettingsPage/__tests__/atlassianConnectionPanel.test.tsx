import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType, type AtlassianConnections } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { JiraConnectionPanel, BitbucketConnectionPanel } from '../Integrations/AtlassianConnectionPanel';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send }) }));

const empty: AtlassianConnections = {
  jira: { url: null, hasToken: false, jql: null, boardId: null },
  bitbucket: { url: null, hasToken: false },
  tokenLocation: 'windows_credential_manager',
  notice: null,
};

function renderPanel(panel: JSX.Element) {
  const client = createTestQueryClient();
  return render(panel, { wrapper: makeQueryWrapper(client) });
}

beforeEach(() => {
  send.mockReset();
});

describe('Jira and Bitbucket connections', () => {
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
    // Nothing to test without an address and a token.
    expect(screen.getByRole('button', { name: 'Test connection' })).toBeDisabled();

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
