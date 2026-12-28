import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type AtlassianConnections, type JiraIssue } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
const settingsLink = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: settingsLink }));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { BoardPage } from '../BoardPage';
import { ISSUE_DRAG_TYPE } from '../IssueCard';

const connected = (patch: Partial<AtlassianConnections['jira']> = {}): AtlassianConnections => ({
  jira: { url: 'https://jira.example.com', hasToken: true, jql: null, boardId: null, ...patch },
  bitbucket: { url: null, hasToken: false },
  confluence: { url: null, hasToken: false },
  tokenLocation: 'windows_credential_manager',
  notice: null,
});

const issue = (key: string, statusId: string, category: string): JiraIssue => ({
  id: key, key,
  fields: { summary: `Summary ${key}`, status: { id: statusId, name: `S${statusId}`, statusCategory: { key: category } }, assignee: { displayName: 'Jane Doe' } },
});

function dataTransfer(key?: string) {
  const data: Record<string, string> = key ? { [ISSUE_DRAG_TYPE]: key } : {};
  return {
    types: Object.keys(data),
    getData: (type: string) => data[type] ?? '',
    setData: (type: string, value: string) => { data[type] = value; },
    dropEffect: 'none', effectAllowed: 'all',
  };
}

function renderPage() {
  return render(<MemoryRouter><BoardPage /></MemoryRouter>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
}

beforeEach(() => {
  send.mockReset();
  settingsLink.mockReset();
  toasts.error.mockReset();
  toasts.success.mockReset();
});
afterEach(cleanup);

describe('the Jira board', () => {
  it('reopens the saved pull requests tab and points to Bitbucket', async () => {
    send.mockResolvedValue(connected());
    render(<MemoryRouter initialEntries={['/board?tab=pullRequests']}><BoardPage /></MemoryRouter>,
      { wrapper: makeQueryWrapper(createTestQueryClient()) });
    fireEvent.click(await screen.findByRole('button', { name: 'Open Jira, Bitbucket & Office settings' }));
    expect(settingsLink).toHaveBeenCalledWith(expect.anything(), { settingId: 'bitbucket-connection' });
  });

  it('without a token says how to connect and asks Jira nothing', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_ATLASSIAN_CONNECTIONS) return connected({ hasToken: false });
      throw new Error(`unexpected ${type}`);
    });
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Open Jira, Bitbucket & Office settings' }));
    expect(settingsLink).toHaveBeenCalledWith(expect.anything(), { settingId: 'jira-connection' });
    expect(screen.getByText(/personal access token for https:\/\/jira.example.com/)).toBeTruthy();
    expect(send.mock.calls.map(call => call[0])).toEqual([MessageType.GET_ATLASSIAN_CONNECTIONS]);
  });

  it('lays the issues out by status category and moves a dropped card with its one transition', async () => {
    let status = { id: '1', category: 'new' };
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_ATLASSIAN_CONNECTIONS: return connected();
        case MessageType.GET_JIRA_BOARDS: return { boards: { values: [] } };
        case MessageType.GET_JIRA_ISSUES:
          return { jql: 'assignee = currentUser()', search: { startAt: 0, maxResults: 50, total: 2, issues: [issue('PRJ-1', status.id, status.category), issue('PRJ-2', '3', 'indeterminate')] } };
        case MessageType.GET_JIRA_TRANSITIONS:
          return { transitions: { transitions: [
            { id: '11', name: 'Start', to: { id: '3', name: 'In Progress', statusCategory: { key: 'indeterminate' } } },
            { id: '31', name: 'Close', to: { id: '6', name: 'Closed', statusCategory: { key: 'done' } } },
          ] } };
        case MessageType.TRANSITION_JIRA_ISSUE:
          expect(payload).toEqual({ key: 'PRJ-1', transitionId: '11' });
          status = { id: '3', category: 'indeterminate' };
          return { status: 'ok' };
        default: throw new Error(`unexpected ${type}`);
      }
    });
    renderPage();
    const todo = await screen.findByRole('region', { name: 'To Do' });
    await within(todo).findByText('Summary PRJ-1');
    const doing = screen.getByRole('region', { name: 'In Progress' });
    expect(within(doing).getByText('Summary PRJ-2')).toBeTruthy();
    expect(screen.getByText('2 of 2 issues')).toBeTruthy();

    fireEvent.dragOver(doing, { dataTransfer: dataTransfer('PRJ-1') });
    fireEvent.drop(doing, { dataTransfer: dataTransfer('PRJ-1') });
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.TRANSITION_JIRA_ISSUE, { key: 'PRJ-1', transitionId: '11' }));
    await waitFor(() => expect(within(screen.getByRole('region', { name: 'In Progress' })).getByText('Summary PRJ-1')).toBeTruthy());
    expect(toasts.success).toHaveBeenCalledWith('PRJ-1 moved to In Progress');
  });

  it('says so when no transition leads into the column, and moves nothing', async () => {
    send.mockImplementation(async (type: string) => {
      switch (type) {
        case MessageType.GET_ATLASSIAN_CONNECTIONS: return connected();
        case MessageType.GET_JIRA_BOARDS: return { boards: { values: [] } };
        case MessageType.GET_JIRA_ISSUES:
          return { jql: 'x', search: { startAt: 0, maxResults: 50, total: 1, issues: [issue('PRJ-1', '1', 'new')] } };
        case MessageType.GET_JIRA_TRANSITIONS:
          return { transitions: { transitions: [{ id: '11', name: 'Start', to: { id: '3', name: 'In Progress', statusCategory: { key: 'indeterminate' } } }] } };
        default: throw new Error(`unexpected ${type}`);
      }
    });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const done = screen.getByRole('region', { name: 'Done' });
    fireEvent.drop(done, { dataTransfer: dataTransfer('PRJ-1') });
    await waitFor(() => expect(toasts.error).toHaveBeenCalledWith('Jira has no transition that takes PRJ-1 into Done.'));
    expect(send.mock.calls.some(call => call[0] === MessageType.TRANSITION_JIRA_ISSUE)).toBe(false);
  });

  it('moves a card from its menu, from the keyboard, and saves a new query', async () => {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_ATLASSIAN_CONNECTIONS: return connected();
        case MessageType.GET_JIRA_BOARDS: return { boards: { values: [{ id: 7, name: 'Team', location: { projectKey: 'PRJ' } }] } };
        case MessageType.GET_JIRA_ISSUES:
          return { jql: 'x', search: { startAt: 0, maxResults: 50, total: 1, issues: [issue('PRJ-1', '1', 'new')] } };
        case MessageType.GET_JIRA_TRANSITIONS:
          return { transitions: { transitions: [{ id: '31', name: 'Close', to: { id: '6', name: 'Closed', statusCategory: { key: 'done' } }, fields: { resolution: { required: true, name: 'Resolution' } } }] } };
        case MessageType.TRANSITION_JIRA_ISSUE: throw new Error('Jira answered 400: resolution: Resolution is required.');
        case MessageType.UPDATE_JIRA_BOARD_VIEW: return connected({ jql: payload?.jql as string });
        default: throw new Error(`unexpected ${type}`);
      }
    });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    // A second press on the button closes the menu it opened.
    const move = screen.getByRole('button', { name: 'Move PRJ-1' });
    const press = () => { fireEvent.pointerDown(move); fireEvent.click(move); };
    press();
    await screen.findByRole('menuitem', { name: /Close → Closed/ });
    press();
    expect(screen.queryByRole('menu')).toBeNull();
    press();
    const item = await screen.findByRole('menuitem', { name: /Close → Closed/ });
    expect(item.textContent).toContain('asks for Resolution');
    fireEvent.click(item);
    await waitFor(() => expect(toasts.error).toHaveBeenCalledWith('Jira answered 400: resolution: Resolution is required.'));

    const query = screen.getByLabelText('JQL');
    fireEvent.change(query, { target: { value: ' project = PRJ ' } });
    fireEvent.submit(query.closest('form')!);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { jql: 'project = PRJ' }));
  });
});
