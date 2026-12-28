import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type AtlassianConnections, type JiraIssue, type JiraSavedQuery, type JiraSprint } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { BoardPage } from '../BoardPage';

type Jira = AtlassianConnections['jira'];

const issue = (key: string, statusId: string, category: string, assignee: string | null = 'Jane Doe'): JiraIssue => ({
  id: key, key,
  fields: { summary: `Summary ${key}`, status: { id: statusId, name: `S${statusId}`, statusCategory: { key: category } }, assignee: assignee ? { displayName: assignee } : null },
});

const DAY = 24 * 60 * 60_000;
const sprint = (id: number, name: string, patch: Partial<JiraSprint> = {}): JiraSprint => ({
  id, name, state: 'active',
  startDate: new Date(Date.now() - 10 * DAY).toISOString(),
  // An hour past four days, so the words do not turn while the test runs.
  endDate: new Date(Date.now() + 4 * DAY + 60 * 60_000).toISOString(),
  ...patch,
});

interface Core {
  jira: Jira;
  /** The board's active sprints. */
  sprints: JiraSprint[];
  /** The issues of the query and of the board. */
  found: JiraIssue[];
  ofBoard: JiraIssue[];
}

/** A core in small: it keeps the board's view and answers the issues from it, as the real one does. */
function core(patch: Partial<Jira> = {}, rest: Partial<Omit<Core, 'jira'>> = {}): Core {
  const state: Core = {
    jira: { url: 'https://jira.example.com', hasToken: true, jql: null, boardId: null, issueSource: 'query', sprintId: null, queries: [], ...patch },
    sprints: [sprint(42, 'Sprint 42', { goal: 'Ship the offline packages' })],
    found: [issue('PRJ-1', '1', 'new'), issue('PRJ-2', '3', 'indeterminate', null)],
    ofBoard: [issue('TEAM-1', '1', 'new', 'Ann Smith'), issue('TEAM-2', '3', 'indeterminate'), issue('TEAM-3', '3', 'indeterminate')],
    ...rest,
  };
  const view = (): AtlassianConnections => ({
    jira: { ...state.jira, queries: [...(state.jira.queries ?? [])] },
    bitbucket: { url: null, hasToken: false },
    confluence: { url: null, hasToken: false },
    tokenLocation: 'windows_credential_manager',
    notice: null,
  });
  const search = (issues: JiraIssue[]) => ({ startAt: 0, maxResults: 50, total: issues.length, issues });
  send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
    switch (type) {
      case MessageType.GET_ATLASSIAN_CONNECTIONS: return view();
      case MessageType.GET_JIRA_BOARDS: return { boards: { values: [{ id: 7, name: 'Team', location: { projectKey: 'PRJ' } }] } };
      case MessageType.GET_JIRA_BOARD_CONFIGURATION: return { configuration: { id: 7, columnConfig: { columns: [
        { name: 'To Do', statuses: [{ id: '1' }] }, { name: 'Doing', statuses: [{ id: '3' }] }, { name: 'Done', statuses: [{ id: '6' }] },
      ] } } };
      case MessageType.UPDATE_JIRA_BOARD_VIEW:
        state.jira = { ...state.jira, ...(payload as Partial<Jira>) };
        return view();
      case MessageType.CREATE_JIRA_QUERY: {
        const { name, jql } = payload as { name: string; jql: string };
        const queries: JiraSavedQuery[] = [...(state.jira.queries ?? [])];
        const at = queries.findIndex(each => each.name.toLowerCase() === name.toLowerCase());
        if (at >= 0) queries[at] = { ...queries[at], jql };
        else queries.push({ id: `q${queries.length + 1}`, name, jql });
        state.jira = { ...state.jira, queries };
        return view();
      }
      case MessageType.DELETE_JIRA_QUERY:
        state.jira = { ...state.jira, queries: (state.jira.queries ?? []).filter(each => each.id !== payload?.id) };
        return view();
      case MessageType.GET_JIRA_ISSUES: {
        if (state.jira.issueSource !== 'board') {
          return { jql: state.jira.jql ?? 'assignee = currentUser()', source: 'query', sprint: null, sprints: [], search: search(state.found) };
        }
        // Only mine: the core puts the assignee in front of the saved filter, and Jira answers the user's.
        const mine = state.jira.onlyMine === true;
        const jql = mine ? (state.jira.jql ? `assignee = currentUser() AND (${state.jira.jql})` : 'assignee = currentUser()') : state.jira.jql;
        const ofBoard = mine ? state.ofBoard.filter(each => each.fields.assignee?.displayName === 'Jane Doe') : state.ofBoard;
        if (state.sprints.length === 0) return { jql, onlyMine: mine, source: 'board', sprint: null, sprints: [], search: search(ofBoard) };
        const picked = state.sprints.find(each => each.id === state.jira.sprintId) ?? state.sprints[0];
        return { jql, onlyMine: mine, source: 'sprint', sprint: picked, sprints: state.sprints, search: search(ofBoard) };
      }
      default: throw new Error(`unexpected ${type}`);
    }
  });
  return state;
}

function renderPage() {
  return render(<MemoryRouter><BoardPage /></MemoryRouter>, { wrapper: makeQueryWrapper(createTestQueryClient()) });
}

const sent = (type: MessageType) => send.mock.calls.filter(call => call[0] === type);

beforeEach(() => {
  send.mockReset();
  toasts.error.mockReset();
  toasts.success.mockReset();
  // The Board remembers its last answers in the browser; each test starts from none.
  localStorage.clear();
});
afterEach(cleanup);

/** Hold Jira's issues until the test lets them go. */
function holdIssues(): () => void {
  const inner = send.getMockImplementation()!;
  const waiting: Array<() => void> = [];
  send.mockImplementation((type: string, payload?: Record<string, unknown>) => (type === MessageType.GET_JIRA_ISSUES
    ? new Promise(resolve => { waiting.push(() => resolve(inner(type, payload))); })
    : inner(type, payload)));
  return () => waiting.splice(0).forEach(go => go());
}

describe('the issues of last time', () => {
  it('draws them at once while Jira is asked again, and Jira\'s answer replaces them', async () => {
    core();
    renderPage();
    await screen.findByText('Summary PRJ-2');
    await waitFor(() => expect(localStorage.getItem('aibridge:boardCache') ?? '').toContain('Summary PRJ-2'));
    cleanup();
    send.mockClear();

    // Jira is slow this time, and PRJ-2 is gone from its answer.
    core({}, { found: [issue('PRJ-1', '1', 'new'), issue('PRJ-9', '1', 'new')] });
    const answer = holdIssues();
    renderPage();
    expect(await screen.findByText('Summary PRJ-2')).toBeTruthy();
    expect(screen.queryByText('Summary PRJ-9')).toBeNull();
    await waitFor(() => expect(sent(MessageType.GET_JIRA_ISSUES).length).toBeGreaterThan(0));

    answer();
    expect(await screen.findByText('Summary PRJ-9')).toBeTruthy();
    expect(screen.queryByText('Summary PRJ-2')).toBeNull();
  });

  it('never draws the issues of another view', async () => {
    core();
    renderPage();
    await screen.findByText('Summary PRJ-2');
    await waitFor(() => expect(localStorage.getItem('aibridge:boardCache') ?? '').toContain('Summary PRJ-2'));
    cleanup();
    send.mockClear();

    // The JQL changed somewhere else: the issues kept are not this view's.
    core({ jql: 'project = OTHER' });
    const answer = holdIssues();
    renderPage();
    await waitFor(() => expect(sent(MessageType.GET_JIRA_ISSUES).length).toBeGreaterThan(0));
    expect(screen.queryByText('Summary PRJ-2')).toBeNull();
    answer();
    expect(await screen.findByText('Summary PRJ-2')).toBeTruthy();
  });
});

describe('where the board\'s issues come from', () => {
  it('narrows the board to my issues and is not offered for the query', async () => {
    core({ boardId: 7, issueSource: 'board' });
    renderPage();
    await screen.findByText('Summary TEAM-1');
    const mine = screen.getByRole('button', { name: 'Only mine' });
    expect(mine.getAttribute('aria-pressed')).toBe('false');

    fireEvent.click(mine);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { onlyMine: true }));
    // Ann's issue is not mine: only Jane's two are left.
    await waitFor(() => expect(screen.queryByText('Summary TEAM-1')).toBeNull());
    expect(screen.getByText('Summary TEAM-2')).toBeTruthy();
    expect(screen.getByText('Summary TEAM-3')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Only mine' }).getAttribute('aria-pressed')).toBe('true');

    // The search's question is the user's own, so the switch is not there.
    fireEvent.click(screen.getByRole('radio', { name: 'My query' }));
    await screen.findByText('Summary PRJ-1');
    expect(screen.queryByRole('button', { name: 'Only mine' })).toBeNull();
  });

  it('says that none of a sprint is mine when the switch leaves nothing', async () => {
    core({ boardId: 7, issueSource: 'board', onlyMine: true }, { ofBoard: [issue('TEAM-1', '1', 'new', 'Ann Smith')] });
    renderPage();
    expect(await screen.findByText("None of this sprint's issues is assigned to you.")).toBeTruthy();
  });

  it('offers the board only once one is chosen, and says what it waits for', async () => {
    core();
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const group = screen.getByRole('radiogroup', { name: 'Issues from' });
    expect(within(group).getByRole('radio', { name: 'My query' }).getAttribute('aria-checked')).toBe('true');
    const board = within(group).getByRole('radio', { name: 'The board' });
    expect(board.getAttribute('aria-disabled')).toBe('true');
    expect(board.getAttribute('title')).toBe('Choose a board first');
    fireEvent.click(board);
    expect(sent(MessageType.UPDATE_JIRA_BOARD_VIEW)).toHaveLength(0);
    // Without a board the picker is about the columns only.
    expect(screen.getByRole('combobox', { name: 'Columns' })).toBeTruthy();
  });

  it('switches to the board, asks for its issues from nothing and shows the sprint they are of', async () => {
    core({ boardId: 7 });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    expect(screen.queryByRole('region', { name: 'Sprint' })).toBeNull();
    expect(screen.getByLabelText('JQL').getAttribute('placeholder')).toBe('Default: my unresolved issues');

    fireEvent.click(screen.getByRole('radio', { name: 'The board' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { issueSource: 'board' }));
    const strip = await screen.findByRole('region', { name: 'Sprint' });
    // The query's cards are gone with the query: only the sprint's are under the sprint's name.
    expect(screen.queryByText('Summary PRJ-1')).toBeNull();
    expect(within(screen.getByRole('region', { name: 'Doing' })).getByText('Summary TEAM-2')).toBeTruthy();
    expect(within(strip).getByRole('heading', { name: 'Sprint 42' })).toBeTruthy();
    expect(within(strip).getByText('Ship the offline packages')).toBeTruthy();
    expect(within(strip).getByText('Ends in 4 days')).toBeTruthy();
    expect(within(strip).getByText('3 of 3 issues')).toBeTruthy();
    expect(screen.getByRole('radio', { name: 'The board' }).getAttribute('aria-checked')).toBe('true');
    // The board is now both the columns and the issues, and the JQL only narrows them.
    expect(screen.getByRole('combobox', { name: 'Board' })).toBeTruthy();
    expect(screen.getByLabelText('JQL').getAttribute('placeholder')).toBe("Narrow the board's issues (may stay empty)");
    expect(sent(MessageType.GET_JIRA_ISSUES)).toHaveLength(2);
  });

  it('calls a saved JQL a filter of the sprint, and clears it', async () => {
    core({ boardId: 7, issueSource: 'board', jql: 'type = Bug' });
    renderPage();
    await screen.findByRole('region', { name: 'Sprint' });
    expect(screen.queryByRole('button', { name: 'Use the default' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Clear the filter' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { jql: null }));
  });

  it('lets one of several active sprints be picked', async () => {
    core({ boardId: 7, issueSource: 'board' }, { sprints: [sprint(42, 'Sprint 42'), sprint(43, 'Sprint 42 Platform', { goal: 'Decode tiles off the main thread' })] });
    renderPage();
    const strip = await screen.findByRole('region', { name: 'Sprint' });
    expect(within(strip).queryByRole('heading')).toBeNull();
    const picker = within(strip).getByRole('combobox', { name: 'Active sprint' });
    expect(picker.textContent).toContain('Sprint 42');
    fireEvent.click(picker);
    fireEvent.click(await screen.findByRole('option', { name: /Sprint 42 Platform/ }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { sprintId: 43 }));
    await waitFor(() => expect(within(screen.getByRole('region', { name: 'Sprint' })).getByText('Decode tiles off the main thread')).toBeTruthy());
  });

  it('says that a sprint past its end has ended', async () => {
    core({ boardId: 7, issueSource: 'board' }, { sprints: [sprint(42, 'Sprint 42', { endDate: new Date(Date.now() - 2 * DAY - 60 * 60_000).toISOString() })] });
    renderPage();
    const strip = await screen.findByRole('region', { name: 'Sprint' });
    expect(within(strip).getByText('Ended 2 days ago')).toBeTruthy();
  });

  it('says so when the board has no active sprint', async () => {
    core({ boardId: 7, issueSource: 'board' }, { sprints: [] });
    renderPage();
    const line = await screen.findByRole('region', { name: 'Sprint' });
    expect(line.getAttribute('data-sprint-strip')).toBe('none');
    expect(within(line).getByText("This board has no active sprint. These are all of the board's issues.")).toBeTruthy();
    expect(within(line).getByText('3 of 3 issues')).toBeTruthy();
    expect(within(screen.getByRole('region', { name: 'To Do' })).getByText('Summary TEAM-1')).toBeTruthy();
  });
});

describe('the lanes and the cards', () => {
  it('invites a card into an empty lane, and says whose a card is', async () => {
    core();
    renderPage();
    await screen.findByText('Summary PRJ-1');
    expect(within(screen.getByRole('region', { name: 'Done' })).getByText('Drop an issue here')).toBeTruthy();
    expect(within(screen.getByRole('region', { name: 'To Do' })).queryByText('Drop an issue here')).toBeNull();
    const card = screen.getByText('Summary PRJ-1').closest('[data-issue]') as HTMLElement;
    const avatar = within(card).getByRole('img', { name: 'Assignee: Jane Doe' });
    expect(avatar.getAttribute('title')).toBe('Assignee: Jane Doe');
    expect(avatar.textContent).toBe('JD');
    expect(within(screen.getByText('Summary PRJ-2').closest('[data-issue]') as HTMLElement).getByText('Unassigned')).toBeTruthy();
  });

  it('invites nothing into a board with no issues, and says what is true of it', async () => {
    core({}, { found: [] });
    renderPage();
    expect(await screen.findByText('No issues match this query.')).toBeTruthy();
    expect(screen.queryByText('Drop an issue here')).toBeNull();
  });

  it('says of an empty sprint that it is empty, not that a query found nothing', async () => {
    core({ boardId: 7, issueSource: 'board' }, { ofBoard: [] });
    renderPage();
    expect(await screen.findByText('This sprint has no issues.')).toBeTruthy();
    expect(screen.queryByText('No issues match this query.')).toBeNull();
  });

  it('says why an issue is in the lane the board does not have', async () => {
    core({ boardId: 7, issueSource: 'board' }, { ofBoard: [issue('TEAM-9', '9', 'indeterminate')] });
    renderPage();
    const lane = await screen.findByRole('region', { name: 'Not on this board' });
    expect(within(lane).getByText("Their status is in none of the board's columns.")).toBeTruthy();
    expect(within(lane).getByText('Summary TEAM-9')).toBeTruthy();
  });
});

describe('saved queries', () => {
  const saved: JiraSavedQuery[] = [
    { id: 'q1', name: 'Team bugs', jql: 'project = PRJ AND type = Bug' },
    { id: 'q2', name: 'In review', jql: 'status = "In Review"' },
  ];
  const openPanel = async () => {
    fireEvent.click(screen.getByRole('button', { name: /^Saved queries/ }));
    return screen.findByRole('dialog', { name: 'Saved queries' });
  };

  it('says what saving does when nothing is saved, and saves the JQL in the field under a name', async () => {
    core({ jql: 'project = PRJ' });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    expect(within(panel).getByText('Save a JQL under a name and come back to it in two clicks.')).toBeTruthy();
    // The form is already open, with the JQL it will keep, and the name has the keyboard.
    expect(within(panel).getByText('project = PRJ')).toBeTruthy();
    const name = within(panel).getByLabelText('Name');
    expect(document.activeElement).toBe(name);
    const save = within(panel).getByRole('button', { name: 'Save' });
    expect(save).toBeDisabled();
    fireEvent.change(name, { target: { value: ' Mine ' } });
    fireEvent.click(save);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_JIRA_QUERY, { name: 'Mine', jql: 'project = PRJ' }));
    // It is listed, marked as the query in use, and the button carries its name.
    const row = await within(panel).findByRole('button', { name: /^Mine/ });
    expect(row.getAttribute('aria-current')).toBe('true');
    expect(screen.getByRole('button', { name: "Saved queries. The query in use: Mine" })).toBeTruthy();
    // Saving a name asked the board nothing: its issues are the same.
    expect(sent(MessageType.GET_JIRA_ISSUES)).toHaveLength(1);
    expect(sent(MessageType.UPDATE_JIRA_BOARD_VIEW)).toHaveLength(0);
  });

  it('has nothing to save while the field is empty', async () => {
    core({ queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    expect(within(panel).getByRole('button', { name: 'Save this query' })).toBeDisabled();
    expect(within(panel).getByText('Type a JQL in the field first.')).toBeTruthy();
  });

  it('says before the click that a name that exists is replaced', async () => {
    core({ jql: 'project = PRJ', queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: 'Save this query' }));
    const name = within(panel).getByLabelText('Name');
    expect(name).toHaveValue('');
    fireEvent.change(name, { target: { value: 'New one' } });
    expect(within(panel).queryByText(/Saving replaces/)).toBeNull();
    expect(within(panel).getByRole('button', { name: 'Save' })).toBeTruthy();
    // The core compares names without case, so the warning does too.
    fireEvent.change(name, { target: { value: 'team BUGS' } });
    expect(within(panel).getByText('A query named Team bugs exists. Saving replaces its JQL.')).toBeTruthy();
    expect(within(panel).queryByRole('button', { name: 'Save' })).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_JIRA_QUERY, { name: 'team BUGS', jql: 'project = PRJ' }));
    const row = await within(panel).findByRole('button', { name: /^Team bugs/ });
    await waitFor(() => expect(row.getAttribute('aria-current')).toBe('true'));
    expect(within(panel).getAllByRole('listitem')).toHaveLength(2);
  });

  it('offers the name of the saved query the field already holds', async () => {
    core({ jql: 'status = "In Review"', queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    // The board's query is marked in the list.
    expect(within(panel).getByRole('button', { name: /^In review/ }).getAttribute('aria-current')).toBe('true');
    expect(within(panel).getByRole('button', { name: /^Team bugs/ }).getAttribute('aria-current')).toBeNull();
    fireEvent.click(within(panel).getByRole('button', { name: 'Save this query' }));
    expect(within(panel).getByLabelText('Name')).toHaveValue('In review');
  });

  it('makes a saved query the board\'s with one click', async () => {
    core({ queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    const row = within(panel).getByRole('button', { name: /^Team bugs/ });
    expect(row.textContent).toContain('project = PRJ AND type = Bug');
    fireEvent.click(row);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.UPDATE_JIRA_BOARD_VIEW, { jql: 'project = PRJ AND type = Bug' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Saved queries' })).toBeNull());
    await waitFor(() => expect(screen.getByLabelText('JQL')).toHaveValue('project = PRJ AND type = Bug'));
    expect(screen.getByRole('button', { name: "Saved queries. The query in use: Team bugs" })).toBeTruthy();
  });

  it('deletes a saved query only after a second, separate click', async () => {
    core({ queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const panel = await openPanel();
    fireEvent.click(within(panel).getByRole('button', { name: 'Delete Team bugs' }));
    expect(sent(MessageType.DELETE_JIRA_QUERY)).toHaveLength(0);
    const ask = within(panel).getByRole('group', { name: 'Delete Team bugs?' });
    // The row's own buttons are gone: nothing chooses or deletes by a second click in the same place.
    expect(within(panel).queryByRole('button', { name: 'Delete Team bugs' })).toBeNull();
    expect(document.activeElement).toBe(within(ask).getByRole('button', { name: 'Delete' }));
    fireEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
    expect(within(panel).queryByRole('group', { name: 'Delete Team bugs?' })).toBeNull();
    expect(sent(MessageType.DELETE_JIRA_QUERY)).toHaveLength(0);

    fireEvent.click(within(panel).getByRole('button', { name: 'Delete Team bugs' }));
    fireEvent.click(within(within(panel).getByRole('group', { name: 'Delete Team bugs?' })).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.DELETE_JIRA_QUERY, { id: 'q1' }));
    await waitFor(() => expect(within(panel).queryByText('Team bugs')).toBeNull());
    expect(within(panel).getByRole('button', { name: /^In review/ })).toBeTruthy();
    // Deleting a saved query does not change what the board asks.
    expect(sent(MessageType.UPDATE_JIRA_BOARD_VIEW)).toHaveLength(0);
  });

  it('closes on Escape and gives the keyboard back to its button', async () => {
    core({ queries: saved });
    renderPage();
    await screen.findByText('Summary PRJ-1');
    const button = screen.getByRole('button', { name: 'Saved queries' });
    expect(button.getAttribute('aria-expanded')).toBe('false');
    const panel = await openPanel();
    expect(button.getAttribute('aria-expanded')).toBe('true');
    // The first saved query has the keyboard, and the arrows walk the list.
    const first = within(panel).getByRole('button', { name: /^Team bugs/ });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(within(panel).getByRole('button', { name: /^In review/ }));
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Saved queries' })).toBeNull());
    expect(document.activeElement).toBe(button);
  });
});
