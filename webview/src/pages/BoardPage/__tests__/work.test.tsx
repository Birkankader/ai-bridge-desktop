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
    isLoading: false,
  }),
  displayNameOf: (project: { name: string }) => project.name,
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
    const post = screen.getByRole('button', { name: 'Post chosen (0)' });
    expect(post).toBeDisabled();
    // Nothing was posted by the review itself.
    expect(send.mock.calls.some(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT)).toBe(false);

    const drafts = screen.getAllByLabelText('Draft comment');
    fireEvent.change(drafts[0], { target: { value: 'new() can fail: handle the error' } });
    fireEvent.click(screen.getAllByLabelText('Post this draft')[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Post chosen (1)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT, {
      projectKey: 'PRJ', slug: 'app', id: 7, text: 'new() can fail: handle the error',
      anchor: { path: 'src/a.rs', line: 2, lineType: 'ADDED', fileType: 'TO' },
    }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('Comments posted: 1'));
    const posted = send.mock.calls.filter(call => call[0] === MessageType.CREATE_BITBUCKET_PULL_REQUEST_COMMENT);
    expect(posted).toHaveLength(1);
    expect(screen.getByText('Posted')).toBeTruthy();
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
    expect(screen.getAllByText('Reviewed from the diff alone, because the agent could not review in a checkout: The helper program is missing.').length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('combobox', { name: /Review in/ }));
    fireEvent.click(await screen.findByRole('option', { name: 'The diff alone (no checkout)' }));
    fireEvent.click(screen.getByRole('button', { name: 'Review again' }));
    expect(await screen.findByText('Read from the diff.')).toBeTruthy();
    expect(screen.getAllByText('Reviewed from the diff alone, without the rest of the code.').length).toBeGreaterThan(0);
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
    const picker = await screen.findByRole('combobox', { name: /Review in/ });

    fireEvent.click(picker);
    fireEvent.click(await screen.findByRole('option', { name: 'Choose a folder...' }));
    expect(await screen.findByText('E:/other/web is not a clone of PRJ/app. Choose a folder whose Git remote is that repository.')).toBeTruthy();
    expect(picker.textContent).toContain("The app's own copy of the repository");

    chosen = 'E:/elsewhere/app';
    fireEvent.click(picker);
    fireEvent.click(await screen.findByRole('option', { name: 'Choose a folder...' }));
    await waitFor(() => expect(picker.textContent).toContain('E:/elsewhere/app'));
    expect(screen.queryByText(/is not a clone of/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Review with the agent' }));
    expect(await screen.findByText('Read in the checkout.')).toBeTruthy();
    expect(send).toHaveBeenCalledWith(MessageType.OPEN_FOLDER_DIALOG, {}, expect.objectContaining({ timeout: expect.any(Number) }));

    // The next time a pull request of this repository opens, the folder is offered without the dialog.
    view.unmount();
    renderWith(<PullRequestsTab connected url="https://bitbucket.example.com" />);
    fireEvent.click(await screen.findByRole('button', { name: /PRJ-1: Reset a password/ }));
    fireEvent.click(await screen.findByRole('tab', { name: /Review drafts/ }));
    fireEvent.click(await screen.findByRole('combobox', { name: /Review in/ }));
    expect(await screen.findByRole('option', { name: 'E:/elsewhere/app' })).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'E:/other/web' })).toBeNull();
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
