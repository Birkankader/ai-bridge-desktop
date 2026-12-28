import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type AtlassianConnections, type ChangelogEntry, type ChangelogView } from '@/shared';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { Route } from '@/router/routes';
import { entry } from './entry';

const { send, listeners, openUrl, openSettingsAt } = vi.hoisted(() => ({
  send: vi.fn(),
  listeners: new Map<string, Set<(message: unknown) => void>>(),
  openUrl: vi.fn(async () => undefined),
  openSettingsAt: vi.fn(),
}));
const subscribe = vi.hoisted(() => (type: string, listener: (message: unknown) => void) => {
  if (!listeners.has(type)) listeners.set(type, new Set());
  listeners.get(type)!.add(listener);
  return () => { listeners.get(type)?.delete(listener); };
});
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe }) }));
vi.mock('@/adapters', async original => ({ ...(await original<typeof import('@/adapters')>()), getAdapter: () => ({ openUrl }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt }));
vi.mock('@/components/AppShell/RailModeSwitch', () => ({ useChatDir: () => 'C:/chats' }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'C:/work/app' }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [{ name: 'app', path: 'C:/work/app' }, { name: 'other', path: 'C:/work/other' }], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { ChangelogTab } from '../ChangelogTab';

const parent = { id: '7', title: 'Changelog', space: 'PRJ', url: 'https://confluence.example.com/pages/viewpage.action?pageId=7' };

/** A core of one project: what the page asks changes it, as the real one does. */
function core(start: Partial<ChangelogView> & { entries?: ChangelogEntry[] } = {}, { connected = true, following = true } = {}) {
  const view: ChangelogView = {
    projects: following ? [{ id: 'p', folder: 'C:/work/app', name: 'app' }] : [],
    project: {
      id: 'p', folder: 'C:/work/app', name: 'app', following, branch: 'main', branches: ['main', 'develop'], language: 'Turkish',
      releasePattern: null, parent: null, problem: null,
    },
    releases: [
      { key: 'unreleased', version: null, date: null, subject: null, count: 0, leftOut: 0, undecided: 0, sent: null },
      { key: 'r1', version: '1.2.0', date: '2026-12-22T10:00:00Z', subject: 'chore: version 1.2.0', count: 2, leftOut: 0, undecided: 2, sent: null },
    ],
    release: 'r1',
    entries: [entry('a', { issues: ['PRJ-1'] }), entry('b', { suggest: 'skip', reason: 'internal' })],
    ...start,
  };
  const change = (patch: Record<string, unknown>) => { view.project = { ...view.project!, ...patch }; };
  const connections = {
    jira: { url: null, hasToken: false }, bitbucket: { url: null, hasToken: false },
    confluence: { url: connected ? 'https://confluence.example.com' : null, hasToken: connected }, tokenLocation: 'unknown',
  } as unknown as AtlassianConnections;
  send.mockImplementation(async (type: string, payload: Record<string, unknown> = {}) => {
    const answer = () => structuredClone(view);
    switch (type) {
      case MessageType.GET_ATLASSIAN_CONNECTIONS: return connections;
      case MessageType.GET_CHANGELOG: return payload.workingDir ? answer() : { projects: view.projects, project: null };
      case MessageType.UPDATE_CHANGELOG_ENTRIES:
        for (const each of payload.entries as Array<Partial<ChangelogEntry>>) {
          view.entries = view.entries!.map(one => (one.commit === each.commit ? { ...one, ...each } : one));
        }
        return answer();
      case MessageType.UPDATE_CHANGELOG_SETTINGS:
        if (payload.parentAddress) change({ parent });
        if (payload.following !== undefined) change({ following: payload.following, branch: payload.branch, language: payload.language });
        return answer();
      case MessageType.REVISE_CHANGELOG_ENTRY:
        view.entries = view.entries!.map(one => (one.commit === payload.commit ? { ...one, text: `${one.text} (${payload.instruction as string})`, mark: null } : one));
        return answer();
      case MessageType.SEND_CHANGELOG:
        view.releases = view.releases!.map(one => (one.key === payload.release
          ? { ...one, sent: { pageId: '9', title: payload.title as string, url: 'https://confluence.example.com/x/9', sentAt: '2026-12-28T10:00:00Z', entries: 1 } } : one));
        return answer();
      default: return answer();
    }
  });
  return view;
}

const open = () => render(<ChangelogTab />, { wrapper: makeQueryWrapper(createTestQueryClient()) });
const row = async (commit: string) => within(await waitFor(() => {
  const found = document.querySelector<HTMLElement>(`[data-changelog-entry="${commit}"]`);
  if (!found) throw new Error(`no row ${commit}`);
  return found;
}));
const asked = (type: MessageType) => send.mock.calls.filter(call => call[0] === type).map(call => call[1] as Record<string, unknown>);

beforeEach(() => { send.mockReset(); listeners.clear(); localStorage.clear(); toasts.error.mockReset(); toasts.success.mockReset(); openSettingsAt.mockReset(); });
afterEach(cleanup);

describe('the changelog', () => {
  it('sends a release only after every entry was decided on, and asks once where it goes', async () => {
    core();
    open();
    const a = await row('a');
    const button = screen.getByRole('button', { name: 'Send to Confluence…' });
    expect(button).toBeDisabled();
    expect(screen.getByText('Mark every entry before sending.')).toBeInTheDocument();

    fireEvent.click(a.getByRole('button', { name: 'Send' }));
    await waitFor(() => expect(a.getByRole('button', { name: 'Send' })).toHaveAttribute('aria-pressed', 'true'));
    const b = await row('b');
    expect(b.getByText('The agent would leave this out: internal')).toBeInTheDocument();
    fireEvent.click(b.getByRole('button', { name: "Don't send" }));
    await waitFor(() => expect(button).toBeEnabled());
    expect(asked(MessageType.UPDATE_CHANGELOG_ENTRIES)).toEqual([
      { workingDir: 'C:/work/app', release: 'r1', entries: [{ commit: 'a', mark: 'send' }] },
      { workingDir: 'C:/work/app', release: 'r1', entries: [{ commit: 'b', mark: 'skip' }] },
    ]);
    expect(asked(MessageType.SEND_CHANGELOG)).toEqual([]);

    fireEvent.click(button);
    const dialog = within(await screen.findByRole('dialog'));
    const page = dialog.getByRole('region', { name: 'The page' });
    expect(page).toHaveTextContent('Newa is there. (PRJ-1)');
    expect(page).not.toHaveTextContent('b is there.');
    expect(dialog.getByText('1 entry is left out.')).toBeInTheDocument();
    expect(dialog.getByLabelText('Page title')).toHaveValue('app 1.2.0');
    const go = dialog.getByRole('button', { name: 'Send to Confluence' });
    expect(go).toBeDisabled();
    fireEvent.change(dialog.getByLabelText('Confluence page'), { target: { value: parent.url } });
    fireEvent.click(go);
    await waitFor(() => expect(asked(MessageType.SEND_CHANGELOG)).toEqual([{ workingDir: 'C:/work/app', release: 'r1', title: 'app 1.2.0' }]));
    expect(asked(MessageType.UPDATE_CHANGELOG_SETTINGS)).toEqual([{ workingDir: 'C:/work/app', release: 'r1', parentAddress: parent.url }]);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    fireEvent.click(await screen.findByRole('button', { name: 'Open the page' }));
    expect(openUrl).toHaveBeenCalledWith('https://confluence.example.com/x/9');
    expect(screen.getByRole('button', { name: 'Send again…' })).toBeEnabled();
  });

  it('has an entry written again in the words of the user, and keeps them when it fails', async () => {
    core({ entries: [entry('a', { mark: 'send' })] });
    open();
    const a = await row('a');
    fireEvent.click(a.getByRole('button', { name: 'Fix' }));
    const how = a.getByLabelText('How should it read instead?');
    fireEvent.change(how, { target: { value: 'shorter' } });
    const answers = send.getMockImplementation()!;
    send.mockImplementationOnce(async () => { throw new Error('The gateway is down'); });
    fireEvent.click(a.getByRole('button', { name: 'Rewrite' }));
    expect(await a.findByRole('alert')).toHaveTextContent('The gateway is down');
    expect(how).toHaveValue('shorter');
    send.mockImplementation(answers);
    fireEvent.click(a.getByRole('button', { name: 'Rewrite' }));
    await waitFor(() => expect(a.getByLabelText('Entry for “feat: a”')).toHaveValue('a is there. (shorter)'));
    // New words wait for the user again.
    expect(a.getByRole('button', { name: 'Send' })).toHaveAttribute('aria-pressed', 'false');
    expect(a.queryByLabelText('How should it read instead?')).toBeNull();
  });

  it('saves words typed over an entry when the field is left, and an emptied field gets them back', async () => {
    core();
    open();
    const a = await row('a');
    const text = a.getByLabelText('Entry for “feat: a”');
    fireEvent.focus(text);
    fireEvent.change(text, { target: { value: '  Better words. ' } });
    fireEvent.blur(text);
    await waitFor(() => expect(asked(MessageType.UPDATE_CHANGELOG_ENTRIES)).toEqual([
      { workingDir: 'C:/work/app', release: 'r1', entries: [{ commit: 'a', text: 'Better words.' }] },
    ]));
    await waitFor(() => expect(text).toHaveValue('Better words.'));
    fireEvent.focus(text);
    fireEvent.change(text, { target: { value: ' ' } });
    fireEvent.blur(text);
    expect(text).toHaveValue('Better words.');
    expect(asked(MessageType.UPDATE_CHANGELOG_ENTRIES)).toHaveLength(1);
  });

  it('marks the rest as suggested in one go, and follows what the core writes meanwhile', async () => {
    const view = core({ entries: [entry('a'), entry('b', { suggest: 'skip' }), entry('c', { state: 'writing', text: '', suggest: null })] });
    open();
    const c = await row('c');
    expect(c.getByText('The agent is writing the entry…')).toBeInTheDocument();
    expect(c.getByRole('button', { name: 'Send' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Mark 2 as suggested' }));
    await waitFor(() => expect(asked(MessageType.UPDATE_CHANGELOG_ENTRIES)).toEqual([
      { workingDir: 'C:/work/app', release: 'r1', entries: [{ commit: 'a', mark: 'send' }, { commit: 'b', mark: 'skip' }] },
    ]));
    expect(document.querySelector('[data-changelog-counts]')).toHaveTextContent('1 to decide · 1 to send · 1 left out');
    view.entries = [...view.entries!.slice(0, 2), entry('c')];
    act(() => listeners.get(MessageType.CHANGELOG_CHANGED)?.forEach(listener => listener({ payload: { id: 'p' } })));
    await waitFor(() => expect(c.getByRole('button', { name: 'Send' })).toBeEnabled());
  });

  it('starts a changelog for the project of the window, on the branch and in the language chosen', async () => {
    core({}, { following: false });
    open();
    expect(await screen.findByRole('heading', { name: 'Keep a changelog for app' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Send to Confluence…' })).toBeNull();
    chooseValue(screen.getByRole('combobox', { name: 'Branch' }), 'develop');
    chooseValue(screen.getByRole('combobox', { name: 'Language' }), 'English');
    fireEvent.click(screen.getByRole('button', { name: 'Start the changelog' }));
    await waitFor(() => expect(asked(MessageType.UPDATE_CHANGELOG_SETTINGS)).toEqual([
      { workingDir: 'C:/work/app', release: 'r1', following: true, branch: 'develop', language: 'English' },
    ]));
    await row('a');
    expect(offeredOptions(screen.getByRole('combobox', { name: 'Project' })).map(option => option.label)).toEqual(['app', 'other']);
  });

  it('says what is missing: a connection, a release to begin from, a branch that is gone', async () => {
    const view = core({ entries: [entry('a', { mark: 'send' })] }, { connected: false });
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Connect Confluence' }));
    expect(openSettingsAt).toHaveBeenCalledWith(Route.SETTINGS_INTEGRATIONS, { settingId: 'confluence-connection' });
    expect(screen.getByRole('button', { name: 'Send to Confluence…' })).toBeDisabled();
    cleanup();
    view.releases = view.releases!.slice(0, 1);
    view.release = 'unreleased';
    open();
    expect(await screen.findByText(/No release commit was found on this branch/)).toBeInTheDocument();
    cleanup();
    view.project = { ...view.project!, problem: 'The branch old is not in this repository.' };
    open();
    expect(await screen.findByText('The branch old is not in this repository.')).toBeInTheDocument();
  });
});
