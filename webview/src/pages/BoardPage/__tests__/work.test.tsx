import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { MessageType, type BitbucketDiff, type BitbucketPullRequest } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({
    projects: [{ name: 'app', path: 'D:/code/app', sessionCount: 1, lastModified: '', createdAt: '' }],
    projectMeta: [],
    favoritePaths: [],
    isLoading: false,
  }),
  displayNameOf: (project: { name: string }) => project.name,
}));
/** The environments of several folders the start dialog lists; none unless a test sets them. */
const places = vi.hoisted(() => ({ ready: false, visible: [] as Array<Record<string, unknown>> }));
vi.mock('@/contexts/WorkspacesContext', () => ({
  useWorkspacesOrNull: () => (places.ready
    ? { status: 'ready', visible: places.visible, windowWorkspace: null, getGitState: async () => ({ branch: 'main', changedFiles: 0 }) }
    : null),
}));
// The workspace dialog's own form is tested with it; here it makes the environment it is asked for.
vi.mock('@/components/Workspaces/WorkspaceDialog', () => ({
  WorkspaceDialog: ({ request, onCreated, onClose }: { request: { mainProject: string | null }; onCreated: (workspace: Record<string, unknown>) => void; onClose: () => void }) => (
    <button type="button" onClick={() => {
      const made = { id: 'w2', name: 'Made here', mainProject: request.mainProject, linkedProjects: ['D:/code/web'], readLinkedClaudeMd: true, createdAt: '', hidden: false };
      places.visible = [...places.visible, made];
      onCreated(made);
      onClose();
    }}>Create the environment</button>
  ),
}));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));
const pending = vi.hoisted(() => ({ set: vi.fn() }));
vi.mock('@/pages/ChatPage/ChatInput/composerEvents', () => ({ setPendingFirstMessage: pending.set }));

import { StartWorkDialog } from '../StartWorkDialog';
import { PullRequestDialog } from '../PullRequestDialog';
import { PullRequestsTab } from '../PullRequestsTab';
import { resetReviews } from '../reviewDrafts';

function Where() {
  const location = useLocation();
  return <p data-testid="where">{location.pathname + location.search}</p>;
}

function renderWith(node: JSX.Element) {
  const Query = makeQueryWrapper(createTestQueryClient());
  return render(<MemoryRouter initialEntries={['/board']}><Query><Where />{node}</Query></MemoryRouter>);
}

const pullRequest: BitbucketPullRequest = {
  id: 7, title: 'PRJ-1: Reset a password', state: 'OPEN', description: 'Why',
  fromRef: { id: 'refs/heads/feature/PRJ-1-x', displayId: 'feature/PRJ-1-x' },
  toRef: { id: 'refs/heads/main', displayId: 'main', repository: { slug: 'app', project: { key: 'PRJ' } } },
  author: { user: { name: 'jdoe', displayName: 'Jane Doe' } },
  reviewers: [{ user: { name: 'me', displayName: 'Me' }, status: 'UNAPPROVED' }],
  links: { self: [{ href: 'https://bitbucket.example.com/pr/7' }] },
};
const diff: BitbucketDiff = { diffs: [{
  source: { toString: 'src/a.rs' }, destination: { toString: 'src/a.rs' },
  hunks: [{ sourceLine: 1, sourceSpan: 2, destinationLine: 1, destinationSpan: 2, segments: [
    { type: 'REMOVED', lines: [{ source: 2, destination: 2, line: '    old();' }] },
    { type: 'ADDED', lines: [{ source: 3, destination: 2, line: '    new();' }] },
  ] }],
}] };

beforeEach(() => {
  places.ready = false;
  places.visible = [];
  send.mockReset();
  pending.set.mockReset();
  toasts.error.mockReset();
  toasts.success.mockReset();
  resetReviews();
});
afterEach(cleanup);

describe('starting a chat from an issue', () => {
  const started = { status: 'ok', key: 'PRJ-1', prompt: 'Work on Jira issue PRJ-1: Reset a password', work: { workingDir: 'D:/code/app', startedAt: 'now' }, branch: 'created' };
  const written = {
    status: 'ok', key: 'PRJ-1', written: true,
    prompt: 'Fix the reset link that expires at once.\n\n---\nJira: PRJ-1',
    attachments: [
      { attachment: { id: '1', filename: 'shot.png', mimeType: 'image/png', size: 6 }, path: 'C:/data/PRJ-1/1-shot.png', attach: 'image', mimeType: 'image/png', base64: 'AAAAAAAA' },
      { attachment: { id: '2', filename: 'steps.txt', mimeType: 'text/plain', size: 12 }, path: 'C:/data/PRJ-1/2-steps.txt', attach: 'file' },
      { attachment: { id: '3', filename: 'dump.zip', mimeType: 'application/zip', size: 99 }, path: 'C:/data/PRJ-1/3-dump.zip', reason: 'not text' },
    ],
  };

  it('puts the folder on the branch, has the model write the task and starts the chat with its attachments', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_ISSUE) return { issue: { id: '1', key: 'PRJ-1', fields: { summary: 'Reset a password' } }, branch: 'feature/PRJ-1-reset-a-password', work: null };
      if (type === MessageType.START_JIRA_ISSUE_WORK) return started;
      if (type === MessageType.WRITE_JIRA_ISSUE_PROMPT) return written;
      throw new Error(`unexpected ${type}`);
    });
    const onClose = vi.fn();
    renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={onClose} />);
    const branch = await screen.findByLabelText('Branch name');
    await waitFor(() => expect(branch).toHaveValue('feature/PRJ-1-reset-a-password'));
    fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.START_JIRA_ISSUE_WORK,
      { key: 'PRJ-1', workingDir: 'D:/code/app', branch: 'feature/PRJ-1-reset-a-password' },
      expect.anything(),
    ));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(send).toHaveBeenCalledWith(MessageType.WRITE_JIRA_ISSUE_PROMPT, { key: 'PRJ-1', language: 'English' }, expect.anything());
    expect(pending.set).toHaveBeenCalledWith({
      workingDir: 'D:/code/app',
      text: written.prompt,
      images: [{ fileName: 'shot.png', mimeType: 'image/png', base64: 'AAAAAAAA', size: 6 }],
      files: [{ fileName: 'steps.txt', absolutePath: 'C:/data/PRJ-1/2-steps.txt', size: 12 }],
    });
    expect(screen.getByTestId('where').textContent).toBe(`/sessions/new?workingDir=${encodeURIComponent('D:/code/app')}`);
  });

  it('says why the model did not write the task and lets the user try again or start with the issue', async () => {
    let attempts = 0;
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_ISSUE) return { issue: { id: '1', key: 'PRJ-1', fields: {} }, branch: 'feature/PRJ-1', work: null };
      if (type === MessageType.START_JIRA_ISSUE_WORK) return started;
      if (type === MessageType.WRITE_JIRA_ISSUE_PROMPT) {
        attempts += 1;
        return { status: 'ok', key: 'PRJ-1', written: false, error: 'The provider did not answer in time.', prompt: 'Work on Jira issue PRJ-1', attachments: [] };
      }
      throw new Error(`unexpected ${type}`);
    });
    const onClose = vi.fn();
    renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={onClose} />);
    await waitFor(() => expect(screen.getByLabelText('Branch name')).toHaveValue('feature/PRJ-1'));
    fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
    expect((await screen.findByRole('alert')).textContent).toBe('The model could not write the task: The provider did not answer in time.');
    expect(pending.set).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(attempts).toBe(2));
    expect(send.mock.calls.filter(([type]) => type === MessageType.START_JIRA_ISSUE_WORK)).toHaveLength(1);
    await screen.findByRole('alert');

    fireEvent.click(await screen.findByRole('button', { name: "Start with the issue's text" }));
    expect(pending.set).toHaveBeenCalledWith({ workingDir: 'D:/code/app', text: 'Work on Jira issue PRJ-1', images: [], files: [] });
    expect(onClose).toHaveBeenCalled();
  });

  it('starts without a branch when the box is unticked, and keeps the dialog on a refusal', async () => {
    send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_JIRA_ISSUE) return { issue: { id: '1', key: 'PRJ-1', fields: {} }, branch: 'feature/PRJ-1', work: null };
      if (type === MessageType.START_JIRA_ISSUE_WORK) throw new Error("fatal: a branch named 'feature/PRJ-1' already exists");
      throw new Error(`unexpected ${type}`);
    });
    const onClose = vi.fn();
    renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={onClose} />);
    await waitFor(() => expect(screen.getByLabelText('Branch name')).toHaveValue('feature/PRJ-1'));
    fireEvent.click(screen.getByLabelText('Put the folder on this branch'));
    fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
    expect((await screen.findByRole('alert')).textContent).toContain('already exists');
    expect(send).toHaveBeenCalledWith(MessageType.START_JIRA_ISSUE_WORK, { key: 'PRJ-1', workingDir: 'D:/code/app', branch: null }, expect.anything());
    expect(onClose).not.toHaveBeenCalled();
    expect(pending.set).not.toHaveBeenCalled();
  });

  it('opens no chat once it was closed, whichever of the two it was waiting for', async () => {
    for (const waitsFor of [MessageType.START_JIRA_ISSUE_WORK, MessageType.WRITE_JIRA_ISSUE_PROMPT]) {
      let answer: (value: unknown) => void = () => {};
      send.mockReset();
      send.mockImplementation((type: string) => (
        type === waitsFor ? new Promise(resolve => { answer = resolve; }) : Promise.resolve(issueAnswers(type))
      ));
      const { unmount } = renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={vi.fn()} />);
      await waitFor(() => expect(screen.getByLabelText('Branch name')).toHaveValue('feature/PRJ-1'));
      fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
      await waitFor(() => expect(send).toHaveBeenCalledWith(waitsFor, expect.anything(), expect.anything()));
      unmount();
      answer(issueAnswers(waitsFor));
      await new Promise(resolve => setTimeout(resolve, 0));
      expect(pending.set).not.toHaveBeenCalled();
      // Closed while the folder was put on the branch: the model is not asked to write either.
      if (waitsFor === MessageType.START_JIRA_ISSUE_WORK) {
        expect(send.mock.calls.some(([type]) => type === MessageType.WRITE_JIRA_ISSUE_PROMPT)).toBe(false);
      }
    }
  });

  const issueAnswers = (type: string) => {
    if (type === MessageType.GET_JIRA_ISSUE) return { issue: { id: '1', key: 'PRJ-1', fields: {} }, branch: 'feature/PRJ-1', work: null };
    if (type === MessageType.START_JIRA_ISSUE_WORK) return started;
    if (type === MessageType.WRITE_JIRA_ISSUE_PROMPT) return written;
    throw new Error(`unexpected ${type}`);
  };

  it('starts in an environment of several folders, puts the ticked ones on the branch and opens the chat in it', async () => {
    places.ready = true;
    places.visible = [{
      id: 'w1', name: 'App and API', mainProject: 'D:/code/app', linkedProjects: ['D:/code/api', 'D:/code/docs'],
      readLinkedClaudeMd: true, createdAt: '', hidden: false, includesProjectChats: true,
    }];
    send.mockImplementation(async (type: string) => issueAnswers(type));
    const onClose = vi.fn();
    renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={onClose} />);
    await waitFor(() => expect(screen.getByLabelText('Branch name')).toHaveValue('feature/PRJ-1'));
    expect(screen.getByRole('combobox', { name: 'Project or environment' })).toHaveTextContent('App and API · 3 folders');
    expect(screen.getByLabelText('Put app on this branch')).toBeChecked();
    expect(screen.getByRole('checkbox', { name: /api/ })).toBeChecked();
    fireEvent.click(screen.getByRole('checkbox', { name: /docs/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.START_JIRA_ISSUE_WORK,
      { key: 'PRJ-1', workingDir: 'D:/code/app', branch: 'feature/PRJ-1', workspace: 'w1', folders: ['D:/code/api'] },
      expect.anything(),
    ));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(pending.set).toHaveBeenCalledWith(expect.objectContaining({ workingDir: 'D:/code/app' }));
    expect(screen.getByTestId('where').textContent).toBe(`/sessions/new?workingDir=${encodeURIComponent('D:/code/app')}&workspace=w1`);
  });

  it('makes a new environment of several folders here and starts in it', async () => {
    places.ready = true;
    send.mockImplementation(async (type: string) => issueAnswers(type));
    renderWith(<StartWorkDialog issueKey="PRJ-1" onClose={vi.fn()} />);
    await waitFor(() => expect(screen.getByLabelText('Branch name')).toHaveValue('feature/PRJ-1'));
    fireEvent.click(screen.getByRole('button', { name: 'New environment with several folders…' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Create the environment' }));
    await waitFor(() => expect(screen.getByRole('combobox', { name: 'Project or environment' })).toHaveTextContent('Made here · 2 folders'));
    expect(screen.getByRole('checkbox', { name: /web/ })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Start chat' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(
      MessageType.START_JIRA_ISSUE_WORK,
      { key: 'PRJ-1', workingDir: 'D:/code/app', branch: 'feature/PRJ-1', workspace: 'w2', folders: ['D:/code/web'] },
      expect.anything(),
    ));
  });
});

describe('opening a pull request', () => {
  it('asks for a push first, drafts the description on request and opens it with its reviewers', async () => {
    let pushed = false;
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUEST_DRAFT:
          return {
            repository: { projectKey: 'PRJ', slug: 'app', remote: 'origin' }, branch: 'feature/PRJ-1-x',
            upstream: pushed ? 'origin/feature/PRJ-1-x' : null, ahead: 0, target: { displayId: 'main' },
            title: 'PRJ-1: Reset a password', pullRequests: { values: [] },
          };
        case MessageType.PUSH_GIT_BRANCH: pushed = true; return { status: 'ok', output: '' };
        case MessageType.WRITE_BITBUCKET_PULL_REQUEST_DESCRIPTION: return { description: 'Adds the reset flow.' };
        case MessageType.GET_BITBUCKET_USERS: return { users: { values: [{ name: 'asmith', displayName: 'Ann Smith' }] } };
        case MessageType.CREATE_BITBUCKET_PULL_REQUEST: expect(payload).toEqual({
          workingDir: 'D:/code/app', title: 'PRJ-1: Reset a password', description: 'Adds the reset flow.',
          target: 'main', reviewers: ['asmith'], key: 'PRJ-1',
        }); return { pullRequest };
        default: throw new Error(`unexpected ${type}`);
      }
    });
    renderWith(<PullRequestDialog workingDir="D:/code/app" issueKey="PRJ-1" onClose={() => {}} />);
    const create = await screen.findByRole('button', { name: 'Open pull request' });
    await waitFor(() => expect(screen.getByLabelText('Title')).toHaveValue('PRJ-1: Reset a password'));
    expect(create).toBeDisabled();
    expect(screen.getByText(/never pushed/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Push' }));
    await waitFor(() => expect(create).toBeEnabled());

    fireEvent.click(screen.getByRole('button', { name: 'Draft with the model' }));
    await waitFor(() => expect(screen.getByLabelText('Description')).toHaveValue('Adds the reset flow.'));
    fireEvent.change(screen.getByLabelText('Reviewers'), { target: { value: 'ann' } });
    fireEvent.click(await screen.findByRole('button', { name: /Ann Smith/ }));
    fireEvent.click(create);
    expect(await screen.findByText('Pull request #7 is open.')).toBeTruthy();
  });
});

describe('reviewing a pull request', () => {
  function answers(extra: (type: string, payload?: Record<string, unknown>) => unknown) {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS:
          return { pullRequests: { values: payload?.role === 'REVIEWER' ? [pullRequest] : [] } };
        case MessageType.GET_BITBUCKET_PULL_REQUEST: return { pullRequest, diff, activities: { values: [] } };
        case MessageType.GET_BITBUCKET_REPOSITORY: return { repository: { projectKey: 'PRJ', slug: 'app', remote: 'origin' } };
        default: {
          const answer = extra(type, payload);
          if (answer === undefined) throw new Error(`unexpected ${type}`);
          return answer;
        }
      }
    });
  }

  it('lists what waits for my review and posts a comment on the line it was written on', async () => {
    answers(type => (type === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT ? { status: 'ok', comment: { id: 1 } } : undefined));
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    const waiting = await screen.findByRole('region', { name: 'Waiting for my review' });
    fireEvent.click(await within(waiting).findByRole('button', { name: /PRJ-1: Reset a password/ }));
    await screen.findByText('new();', { exact: false });
    // Two lines share the number 2 (removed, then added): the second button is the added line's.
    fireEvent.click(screen.getAllByRole('button', { name: 'Comment on src/a.rs:2' })[1]);
    fireEvent.change(screen.getByLabelText('Comment'), { target: { value: ' Why not keep old()? ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Post' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'Why not keep old()?',
      anchor: { path: 'src/a.rs', line: 2, lineType: 'ADDED', fileType: 'TO' },
    }));
  }, 10_000);

  it('keeps a review as drafts and posts only the ones the user ticks', async () => {
    answers((type, payload) => {
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        // With no folder chosen the agent reads the branch in the app's own copy: the request names no place.
        expect(payload).toEqual({ projectKey: 'PRJ', slug: 'app', id: 7 });
        return { status: 'ok', source: 'model', summary: 'One real problem.', drafts: [
          { text: 'new() can fail', severity: 'bug', anchor: { path: 'src/a.rs', line: 2, lineType: 'ADDED', fileType: 'TO' } },
          { text: 'rename this', severity: 'nit' },
        ] };
      }
      if (type === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return { status: 'ok', comment: { id: 1 } };
      return undefined;
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Review with the agent' }));
    expect(await screen.findByText('One real problem.')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Post to Bitbucket' })).toBeDisabled();
    // Nothing was posted by the review itself.
    expect(send.mock.calls.some(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT)).toBe(false);
    // The bug is drawn first, under its file, with its line from the diff open; the small thing waits on the pull request as a whole.
    const bug = screen.getByText('new() can fail').closest<HTMLElement>('[data-finding]')!;
    expect(bug.closest('[data-file]')?.getAttribute('data-file')).toBe('src/a.rs');
    const code = within(bug).getByRole('group', { name: 'a.rs, line 2' });
    expect(code.querySelector('[data-hit]')?.textContent).toContain('new();');
    expect(screen.getByText('rename this').closest('[data-file]')?.getAttribute('data-file')).toBe('');
    expect(screen.getByText('2 findings in 1 file')).toBeTruthy();

    // A draft is text to read until Edit turns it into an editor.
    expect(screen.queryByLabelText('Draft comment')).toBeNull();
    fireEvent.click(within(bug).getByRole('button', { name: 'Edit' }));
    fireEvent.change(within(bug).getByLabelText('Draft comment'), { target: { value: 'new() can fail: handle the error' } });
    fireEvent.click(within(bug).getByRole('button', { name: 'Done' }));
    expect(within(bug).getByText('new() can fail: handle the error')).toBeTruthy();
    expect(within(bug).getByText('edited')).toBeTruthy();
    fireEvent.click(within(bug).getByRole('checkbox', { name: 'Choose this draft' }));
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (1)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'new() can fail: handle the error',
      anchor: { path: 'src/a.rs', line: 2, lineType: 'ADDED', fileType: 'TO' },
    }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('Comments posted: 1'));
    const posted = send.mock.calls.filter(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT);
    expect(posted).toHaveLength(1);
    // The posted one leaves the list for the closed group at the end.
    const group = screen.getByRole('region', { name: 'Posted to Bitbucket' });
    expect(group.querySelector('[data-kind="posted"]')?.textContent).toBe('1');
    expect(screen.getByRole('tab', { name: 'Review drafts (1)' })).toBeTruthy();
  }, 10_000);

  it('lists a finding on a file the diff does not have under that file, and posts it with its place in the text', async () => {
    const place = 'src/web/Panel.java';
    answers(type => {
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        return { status: 'ok', source: 'model', summary: 'One race.', drafts: [
          { text: `${place}:12: dispose() races the listener`, severity: 'bug', place: { path: place, line: 12 } },
          { text: 'rename this', severity: 'nit' },
        ] };
      }
      if (type === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT) return { status: 'ok', comment: { id: 1 } };
      return undefined;
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Review with the agent' }));
    // Under its own file, not on the pull request as a whole; the place is said once, by the heading and the line.
    const race = (await screen.findByText('dispose() races the listener')).closest<HTMLElement>('[data-finding]')!;
    const file = race.closest<HTMLElement>('[data-file]')!;
    expect(file.getAttribute('data-file')).toBe(place);
    expect(within(file).getByText('Not in the diff')).toBeTruthy();
    expect(within(file).queryByRole('button', { name: 'Open in Changes' })).toBeNull();
    expect(within(race).getByText('line 12').tagName).toBe('SPAN');
    expect(screen.getByText('rename this').closest('[data-file]')?.getAttribute('data-file')).toBe('');
    expect(screen.getByText('2 findings in 1 file')).toBeTruthy();
    // Posted on the pull request, with the place at the start of its text as the reviewer's draft has it.
    fireEvent.click(within(race).getByRole('checkbox', { name: 'Choose this draft' }));
    fireEvent.click(screen.getByRole('button', { name: 'Post to Bitbucket (1)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: `${place}:12: dispose() races the listener`,
    }));
  }, 10_000);

  it('says why a review fell back to the diff, and reads the diff alone only when asked', async () => {
    let asked = 0;
    answers((type, payload) => {
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        asked += 1;
        if (asked === 1) {
          expect(payload).toEqual({ projectKey: 'PRJ', slug: 'app', id: 7 });
          return { status: 'ok', source: 'model', fallback: 'The helper program is missing.', summary: 'Fell back.', drafts: [] };
        }
        expect(payload).toEqual({ projectKey: 'PRJ', slug: 'app', id: 7, diffOnly: true });
        return { status: 'ok', source: 'model', summary: 'Read from the diff.', drafts: [] };
      }
      return undefined;
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Review with the agent' }));
    expect(await screen.findByText('Fell back.')).toBeTruthy();
    const mark = () => document.querySelector<HTMLElement>('.board-findings-source')!;
    expect(mark().getAttribute('data-fallback')).toBe('');
    expect(mark().getAttribute('title')).toBe('Reviewed from the diff alone, because the agent could not review in a checkout: The helper program is missing.');
    expect(document.querySelector('[data-review-place]')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Review options' }));
    const menu = await screen.findByRole('menu', { name: 'Review options' });
    expect(within(menu).getByRole('menuitemcheckbox', { name: /^The app's own copy/ }).getAttribute('aria-checked')).toBe('true');
    fireEvent.click(within(menu).getByRole('menuitemcheckbox', { name: /^The diff alone \(no checkout\)/ }));
    expect(document.querySelector('[data-review-place]')?.textContent).toBe('Reviews in: The diff alone (no checkout)');
    fireEvent.click(screen.getByRole('button', { name: 'Review again' }));
    expect(await screen.findByText('Read from the diff.')).toBeTruthy();
    expect(mark().getAttribute('title')).toBe('Reviewed from the diff alone, without the rest of the code.');
    expect(mark().textContent).toMatch(/^Diff only/);
    expect(asked).toBe(2);
  }, 10_000);

  it('reviews in a folder chosen in the dialog, once it is a clone of the repository, and offers it again', async () => {
    localStorage.removeItem('aibridge:reviewFolders');
    let chosen = 'E:/other/web';
    answers((type, payload) => {
      if (type === MessageType.OPEN_FOLDER_DIALOG) return { path: chosen };
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        expect(payload).toMatchObject({ projectKey: 'PRJ', slug: 'app', id: 7, workingDir: 'E:/elsewhere/app' });
        return { status: 'ok', source: 'agent', summary: 'Read in the checkout.', drafts: [] };
      }
      return undefined;
    });
    const answer = send.getMockImplementation()!;
    // E:/other/web is a clone of another repository; E:/elsewhere/app is one of this one.
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => (
      type === MessageType.GET_BITBUCKET_REPOSITORY && payload?.workingDir === 'E:/other/web'
        ? { repository: { projectKey: 'WEB', slug: 'site', remote: 'origin' } }
        : answer(type, payload)));
    const view = renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    const picker = await screen.findByRole('button', { name: 'Review options' });

    fireEvent.click(picker);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Choose a folder...' }));
    expect(await screen.findByText('E:/other/web is not a clone of PRJ/app. Choose a folder whose Git remote is that repository.')).toBeTruthy();
    // The app's own copy is still the place: the head names none other.
    expect(document.querySelector('[data-review-place]')).toBeNull();

    chosen = 'E:/elsewhere/app';
    fireEvent.click(picker);
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Choose a folder...' }));
    await waitFor(() => expect(document.querySelector('[data-review-place]')?.textContent).toBe('Reviews in: E:/elsewhere/app'));
    expect(screen.queryByText(/is not a clone of/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Review with the agent' }));
    expect(await screen.findByText('Read in the checkout.')).toBeTruthy();
    expect(send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.objectContaining({ timeout: expect.any(Number) }));

    // The next time a pull request of this repository opens, the folder is offered without the dialog.
    view.unmount();
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Review options' }));
    expect(await screen.findByRole('menuitemcheckbox', { name: /^E:\/elsewhere\/app/ })).toBeTruthy();
    expect(screen.queryByRole('menuitemcheckbox', { name: /^E:\/other\/web/ })).toBeNull();
  }, 10_000);

  it('reviews with a team the user picks, names it while it runs and once saved, and leaves it out of the diff alone', async () => {
    const teams = { templates: [
      { id: 't-1', name: 'Backend', description: '', agents: ['code-reviewer', 'gone-agent'], color: 'cyan', plan: { goal: '', steps: [{ title: 'Check', prompt: '', agent: 'debugger' }] }, createdAt: null, updatedAt: null },
      { id: 't-2', name: 'Nobody', description: '', agents: ['gone-agent'], createdAt: null, updatedAt: null },
    ] };
    const agents = { folder: '', notice: null, agents: [
      { name: 'code-reviewer', enabled: true }, { name: 'debugger', enabled: true }, { name: 'gone-agent', enabled: false },
    ] };
    const payloads: Array<Record<string, unknown> | undefined> = [];
    let finish: (answer: unknown) => void = () => {};
    answers((type, payload) => {
      if (type === MessageType.GET_NATIVE_TEAM_TEMPLATES) return teams;
      if (type === MessageType.GET_NATIVE_AGENTS) return agents;
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        payloads.push(payload);
        if (payload?.diffOnly) return { status: 'ok', source: 'model', summary: 'Read from the diff.', drafts: [] };
        return new Promise(resolve => { finish = resolve; });
      }
      return undefined;
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));

    fireEvent.click(await screen.findByRole('button', { name: 'Review options' }));
    let menu = await screen.findByRole('menu', { name: 'Review options' });
    // The default reviewers are chosen; a team with no agent on cannot be picked.
    expect(within(menu).getByRole('menuitemcheckbox', { name: /^The app's reviewers/ }).getAttribute('aria-checked')).toBe('true');
    await waitFor(() => expect(within(menu).getByRole('menuitemcheckbox', { name: /^Backend/ }).textContent).toContain('2 subagents'));
    expect(within(menu).getByRole('menuitemcheckbox', { name: /^Nobody/ })).toBeDisabled();
    fireEvent.click(within(menu).getByRole('menuitemcheckbox', { name: /^Backend/ }));
    expect(document.querySelector('[data-review-chosen-team="t-1"]')?.textContent).toBe('Reviewed by the team Backend');

    fireEvent.click(screen.getByRole('button', { name: 'Review with the agent' }));
    await waitFor(() => expect(payloads).toEqual([{ projectKey: 'PRJ', slug: 'app', id: 7, teamId: 't-1' }]));
    // While it runs, the review is the team's.
    await waitFor(() => expect(document.querySelector('[data-agent-presence="reviewing"][data-review-team="t-1"]')?.textContent).toContain('Team Backend'));

    finish({
      status: 'ok', source: 'agent', summary: 'The team read it.', drafts: [], reviewers: 2, audited: true,
      team: { id: 't-1', name: 'Backend', agents: ['code-reviewer', 'debugger'], unavailable: ['gone-agent'], color: 'cyan' },
    });
    expect(await screen.findByText('The team read it.')).toBeTruthy();
    const mark = document.querySelector<HTMLElement>('.board-findings-source')!;
    expect(mark.textContent).toMatch(/^Team, 2 subagents/);
    expect(mark.getAttribute('title')).toBe(
      'Reviewed by the team Backend: its subagents code-reviewer, debugger read the branch in a read-only checkout, each as its own instructions say. '
      + 'An auditor checked their findings against the code and merged them into this review. Left out because they are off or missing: gone-agent.',
    );

    // The diff alone takes no team.
    fireEvent.click(screen.getByRole('button', { name: 'Review options' }));
    menu = await screen.findByRole('menu', { name: 'Review options' });
    fireEvent.click(within(menu).getByRole('menuitemcheckbox', { name: /^The diff alone \(no checkout\)/ }));
    expect(document.querySelector('[data-review-chosen-team]')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Review again' }));
    expect(await screen.findByText('Read from the diff.')).toBeTruthy();
    expect(payloads[1]).toEqual({ projectKey: 'PRJ', slug: 'app', id: 7, diffOnly: true });
  }, 10_000);

  it('sends a verdict only on its button', async () => {
    answers(type => (type === MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS ? { status: 'ok', participant: {} } : undefined));
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    await screen.findByText('new();', { exact: false });
    expect(send.mock.calls.some(call => call[0] === MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS)).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Needs work' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS, { projectKey: 'PRJ', slug: 'app', id: 7, status: 'NEEDS_WORK' }));
  }, 10_000);

  it('shows which verdict is mine, moves it, and takes it back when it is pressed again', async () => {
    let status: 'APPROVED' | 'NEEDS_WORK' | 'UNAPPROVED' = 'APPROVED';
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS:
          return { pullRequests: { values: payload?.role === 'REVIEWER' ? [pullRequest] : [] } };
        case MessageType.GET_BITBUCKET_PULL_REQUEST:
          // Bitbucket names the token's user in another case than the reviewer list does.
          return { pullRequest: { ...pullRequest, reviewers: [
            { user: { name: 'me', displayName: 'Me' }, status },
            { user: { name: 'asmith', displayName: 'Ann Smith' }, status: 'APPROVED' },
          ] }, diff, activities: { values: [] }, me: 'ME' };
        case MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS:
          status = payload?.status as typeof status;
          return { status: 'ok', participant: {} };
        default: return {};
      }
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const verdicts = await screen.findByRole('group', { name: 'Your verdict' });
    const approve = within(verdicts).getByRole('button', { name: 'Approve' });
    const needsWork = within(verdicts).getByRole('button', { name: 'Needs work' });
    await waitFor(() => expect(approve.getAttribute('aria-pressed')).toBe('true'));
    expect(needsWork.getAttribute('aria-pressed')).toBe('false');
    expect(approve.getAttribute('title')).toBe('Your verdict. Press it again to take it back.');
    // The reviewers are one stack: how many approved, and each one's verdict in its tooltip.
    const stack = document.querySelector<HTMLElement>('[data-reviewers]')!;
    expect(stack.textContent).toContain('2/2 approved');
    expect(stack.getAttribute('title')).toBe('Me: approved\nAnn Smith: approved');
    // Knowing the user, the menu needs no way of its own to take a verdict back.
    fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
    expect(screen.queryByRole('menuitem', { name: 'Clear my verdict' })).toBeNull();
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    fireEvent.click(needsWork);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS, { projectKey: 'PRJ', slug: 'app', id: 7, status: 'NEEDS_WORK' }));
    await waitFor(() => expect(needsWork.getAttribute('aria-pressed')).toBe('true'));
    expect(approve.getAttribute('aria-pressed')).toBe('false');
    fireEvent.click(needsWork);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS, { projectKey: 'PRJ', slug: 'app', id: 7, status: 'UNAPPROVED' }));
    await waitFor(() => expect(needsWork.getAttribute('aria-pressed')).toBe('false'));
  }, 10_000);

  it('offers taking a verdict back in the menu when it does not know who the user is', async () => {
    answers(type => (type === MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS ? { status: 'ok', participant: {} } : undefined));
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const verdicts = await screen.findByRole('group', { name: 'Your verdict' });
    expect(within(verdicts).getByRole('button', { name: 'Approve' }).hasAttribute('aria-pressed')).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Clear my verdict' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SET_BITBUCKET_PULL_REQUEST_STATUS, { projectKey: 'PRJ', slug: 'app', id: 7, status: 'UNAPPROVED' }));
  }, 10_000);

  it('moves through the findings with the keys, filters them by kind and opens a line in Changes', async () => {
    answers((type) => {
      if (type === MessageType.REVIEW_BITBUCKET_PULL_REQUEST) {
        return { status: 'ok', source: 'model', summary: 'Two things.', drafts: [
          { text: 'new() can fail', severity: 'bug', anchor: { path: 'src/a.rs', line: 2, lineType: 'ADDED', fileType: 'TO' } },
          { text: 'rename this', severity: 'nit' },
        ] };
      }
      return undefined;
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Review with the agent' }));
    expect(await screen.findByText('Two things.')).toBeTruthy();
    const rowOf = (text: string) => screen.getByText(text).closest<HTMLElement>('[data-finding]')!;

    // The general one is first; j goes to the next, x chooses it, k comes back.
    const general = rowOf('rename this');
    general.focus();
    fireEvent.keyDown(general, { key: 'j' });
    expect(document.activeElement).toBe(rowOf('new() can fail'));
    fireEvent.keyDown(rowOf('new() can fail'), { key: 'x' });
    expect(rowOf('new() can fail').hasAttribute('data-selected')).toBe(true);
    expect(screen.getByText('1 of 2 chosen')).toBeTruthy();
    // c folds its code away, e opens the editor and Escape leaves it without closing the pull request.
    fireEvent.keyDown(rowOf('new() can fail'), { key: 'c' });
    expect(within(rowOf('new() can fail')).queryByRole('group', { name: 'a.rs, line 2' })).toBeNull();
    fireEvent.keyDown(rowOf('new() can fail'), { key: 'e' });
    const editor = within(rowOf('new() can fail')).getByLabelText('Draft comment');
    fireEvent.keyDown(editor, { key: 'Escape' });
    expect(within(rowOf('new() can fail')).queryByLabelText('Draft comment')).toBeNull();
    expect(screen.getByRole('dialog', { name: 'Pull request #7' })).toBeTruthy();
    fireEvent.keyDown(rowOf('new() can fail'), { key: 'k' });
    expect(document.activeElement).toBe(rowOf('rename this'));
    // Delete discards, with the way back on its line.
    fireEvent.keyDown(rowOf('rename this'), { key: 'Delete' });
    expect(screen.getByText('Draft discarded.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));

    // A kind's filter shows only its findings, and pressed again shows all of them.
    const filters = screen.getByRole('toolbar', { name: 'Filter the findings by kind' });
    fireEvent.click(within(filters).getByRole('button', { name: /^Bug/ }));
    expect(screen.queryByText('rename this')).toBeNull();
    expect(screen.getByText('new() can fail')).toBeTruthy();
    fireEvent.click(within(filters).getByRole('button', { name: /^Bug/ }));
    expect(screen.getByText('rename this')).toBeTruthy();

    // Its line opens in Changes, marked.
    fireEvent.click(within(rowOf('new() can fail')).getByRole('button', { name: 'line 2' }));
    expect(screen.getByRole('tab', { name: /^Changes/ }).getAttribute('aria-selected')).toBe('true');
    await waitFor(() => expect(document.querySelector('[data-diff-focus]')?.textContent).toContain('new();'));
  }, 10_000);

  it('merges only after the confirmation, at the version the page shows', async () => {
    const versioned = { ...pullRequest, version: 3 };
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS:
          return { pullRequests: { values: payload?.role === 'REVIEWER' ? [versioned] : [] } };
        case MessageType.GET_BITBUCKET_PULL_REQUEST:
          return { pullRequest: versioned, diff, activities: { values: [] }, merge: { canMerge: true, conflicted: false, vetoes: [] } };
        case MessageType.MERGE_BITBUCKET_PULL_REQUEST: return { status: 'ok', pullRequest: { ...versioned, state: 'MERGED' } };
        default: return {};
      }
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Merge' }));
    expect(await screen.findByText(/feature\/PRJ-1-x is merged into main/)).toBeTruthy();
    expect(send.mock.calls.some(call => call[0] === MessageType.MERGE_BITBUCKET_PULL_REQUEST)).toBe(false);
    const buttons = screen.getAllByRole('button', { name: 'Merge' });
    fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.MERGE_BITBUCKET_PULL_REQUEST, { projectKey: 'PRJ', slug: 'app', id: 7, version: 3 }, { timeout: 120_000 }));
  }, 10_000);

  it('keeps Merge off while Bitbucket vetoes it', async () => {
    send.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUESTS:
          return { pullRequests: { values: payload?.role === 'REVIEWER' ? [pullRequest] : [] } };
        case MessageType.GET_BITBUCKET_PULL_REQUEST:
          return { pullRequest: { ...pullRequest, version: 1 }, diff, activities: { values: [] }, merge: { canMerge: false, conflicted: false, vetoes: [{ summaryMessage: 'Requires 2 approvals' }] } };
        default: return {};
      }
    });
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    const merge = await screen.findByRole('button', { name: 'Merge' });
    expect(merge).toBeDisabled();
    expect(merge.getAttribute('title')).toBe('Requires 2 approvals');
  }, 10_000);
});
