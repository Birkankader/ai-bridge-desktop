import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { i18n } from '@/i18n';
import { MessageType, type BitbucketActivity, type BitbucketDiff, type BitbucketPullRequest } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [{ path: 'C:/src/odeme', name: 'odeme' }, { path: 'C:/src/web', name: 'web' }], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
const toasts = vi.hoisted(() => Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { takePendingFirstMessage } from '@/pages/ChatPage/ChatInput/composerEvents';
import { exportEntries } from '../commentExport';
import { buildEntries, fixDefaults, fixMessage } from '../commentFix';
import { PullRequestView } from '../PullRequestView';
import { resetReviews, type Review } from '../reviewDrafts';

const ref = { projectKey: 'PAY', slug: 'odeme', id: 42 };
const pullRequest: BitbucketPullRequest = {
  id: 42, title: 'Ödeme akışında İş kuralı', state: 'OPEN',
  fromRef: { id: 'refs/heads/feature/şube', displayId: 'feature/şube' },
  toRef: { id: 'refs/heads/main', displayId: 'main' },
  author: { user: { name: 'ayse', displayName: 'Ayşe Yılmaz' } },
  links: { self: [{ href: 'https://bitbucket.example.com/pr/42' }] },
};
const diff: BitbucketDiff = { diffs: [] };
const activities: BitbucketActivity[] = [
  {
    id: 1, action: 'COMMENTED', commentAnchor: { path: 'src/ödeme.rs', line: 12 },
    comment: { id: 10, text: 'Bu satır ığdır değişkenini boş bırakıyor.\nBir de adı yanlış.', author: { name: 'ali', displayName: 'Ali Şen' },
      comments: [{ id: 11, text: 'Adı da değişsin.', author: { name: 'can', displayName: 'Can' } }] },
  },
  {
    id: 2, action: 'COMMENTED', commentAnchor: { path: 'src/eski.rs', line: 3 },
    comment: { id: 20, text: 'Bu çözüldü.', author: { name: 'ali', displayName: 'Ali Şen' }, state: 'RESOLVED',
      comments: [{ id: 21, text: 'Tamam.', author: { name: 'ayse' } }] },
  },
  { id: 3, action: 'COMMENTED', comment: { id: 30, text: 'Genel bir not.', author: { name: 'can' } } },
];
const failedBuild = { state: 'FAILED', key: 'ci', name: 'CI #41', url: 'https://ci.example.com/41', description: '2 tests failed\nOdemeTest' };
const builds = [failedBuild, { state: 'SUCCESSFUL', key: 'lint', name: 'Lint' }, { state: 'INPROGRESS', key: 'e2e', name: 'E2E' }];
const review: Review = {
  source: 'model', agent: null, summary: 'İki sorun.', score: 64, verdict: 'changes', reviewedAt: '2026-11-21T08:00:00Z',
  drafts: [
    { id: 1, draftId: 0, text: 'Hata yutuluyor.', severity: 'bug', anchor: { path: 'src/ödeme.rs', line: 30 }, selected: false, posted: false },
    { id: 2, draftId: 1, text: 'Adı değiştirin.', severity: 'nit', selected: false, posted: true },
  ],
};

beforeEach(async () => {
  send.mockReset();
  resetReviews();
  takePendingFirstMessage('C:/src/odeme');
  await i18n.changeLanguage('en');
});
afterEach(cleanup);

describe('what the fix in a chat offers and writes', () => {
  it('ticks the open threads and the drafts not posted, and marks a resolved thread', () => {
    const entries = exportEntries(activities, review, 'AI Bridge review');
    expect(entries.find(entry => entry.id === 'comment:20')).toMatchObject({ resolved: true, thread: 'comment:20' });
    expect(entries.find(entry => entry.id === 'comment:21')).toMatchObject({ resolved: true, thread: 'comment:20', depth: 1 });
    expect([...fixDefaults(entries)]).toEqual(['comment:10', 'comment:11', 'comment:30', 'draft:1']);
  });

  it('writes each chosen comment with its place, author and replies, in Turkish', async () => {
    await i18n.changeLanguage('tr');
    const t = i18n.getFixedT('tr', 'board');
    const entries = exportEntries(activities, review, 'AI Bridge incelemesi');
    const text = fixMessage({
      t, ref, pullRequest, url: 'https://bitbucket.example.com/pr/42', entries,
      chosen: new Set(['comment:10', 'comment:11', 'comment:21', 'draft:1']), note: '  Testleri de çalıştır.  ',
      branch: { name: 'feature/şube', ahead: 0, behind: 0 },
    });
    expect(text).toContain('PAY/odeme #42 pull request\'indeki ("Ödeme akışında İş kuralı", feature/şube → main)');
    expect(text).toContain("Bu klasör pull request'in dalında: feature/şube.");
    expect(text).toContain('Pull request: https://bitbucket.example.com/pr/42');
    expect(text).toContain('## Yorumlar (3)');
    // The reply under its ticked comment, the comment's lines quoted one by one.
    expect(text).toContain('### 1. src/ödeme.rs:12 · Ali Şen\n> Bu satır ığdır değişkenini boş bırakıyor.\n> Bir de adı yanlış.\nYanıtlar:\n- Can: Adı da değişsin.');
    // A reply ticked without its comment is an item of its own, said to be a reply.
    expect(text).toContain('### 2. src/eski.rs:3 · ayse\nBir konuşmadaki yanıt\n> Tamam.');
    expect(text).toContain(`### 3. src/ödeme.rs:30 · AI Bridge incelemesi\nUygulamanın incelemesinden · Ciddiyet: ${t('review.severity.bug')}\n> Hata yutuluyor.`);
    expect(text.endsWith('## Notum\nTestleri de çalıştır.')).toBe(true);
    expect(text).not.toContain('Genel bir not.');
  });

  it('offers each failed build, ticks it, and writes it before the comments with its page and words', () => {
    const t = i18n.getFixedT('en', 'board');
    const entries = [...buildEntries(builds), ...exportEntries(activities, null, 'AI Bridge review')];
    expect(entries[0]).toMatchObject({ id: 'build:ci', kind: 'build', author: 'CI #41', url: 'https://ci.example.com/41' });
    expect(entries.filter(entry => entry.kind === 'build')).toHaveLength(1);
    expect([...fixDefaults(entries)]).toEqual(['build:ci', 'comment:10', 'comment:11', 'comment:30']);
    expect([...fixDefaults(entries, 'builds')]).toEqual(['build:ci']);

    const base = { t, ref, pullRequest, url: null, entries, note: '', branch: { name: 'feature/şube', ahead: 0, behind: 0 } };
    const only = fixMessage({ ...base, chosen: new Set(['build:ci']) });
    expect(only.startsWith('Make the failed builds below pass on pull request PAY/odeme #42')).toBe(true);
    expect(only).toContain('run the same build or tests here');
    expect(only).toContain('## Failed builds (1)\n\n### 1. CI #41\nBuild page: https://ci.example.com/41\n> 2 tests failed\n> OdemeTest');
    expect(only).not.toContain('## Comments');
    expect(only).not.toContain('For each comment');

    const both = fixMessage({ ...base, chosen: new Set(['build:ci', 'comment:30']) });
    expect(both).toContain('and fix the review comments under them');
    expect(both.indexOf('## Failed builds (1)')).toBeLessThan(both.indexOf('## Comments (1)'));
    expect(both).toContain('### 1. On the pull request · can');
  });

  it('says when the folder was not moved, or when its branch went apart from Bitbucket\'s', () => {
    const t = i18n.getFixedT('en', 'board');
    const entries = exportEntries(activities, null, 'AI Bridge review');
    const base = { t, ref, pullRequest, url: null, entries, chosen: new Set(['comment:30']), note: '' };
    const unmoved = fixMessage({ ...base, branch: null });
    expect(unmoved).toContain("Work on the pull request's branch, feature/şube: check that this folder is on it");
    expect(unmoved).toContain('### 1. On the pull request · can');
    expect(unmoved).not.toContain('Pull request:');
    expect(unmoved).not.toContain('My note');
    const apart = fixMessage({ ...base, branch: { name: 'feature/şube', ahead: 2, behind: 1 } });
    expect(apart).toContain('went apart (2 commits only here, 1 only on Bitbucket)');
  });
});

describe('fixing from the pull request page', () => {
  const repositoryOf = (dir?: string) => (dir === 'C:/src/odeme' ? { projectKey: 'PAY', slug: 'odeme' } : { projectKey: 'WEB', slug: 'web' });
  function answers(
    switched: () => unknown,
    buildsPage: unknown = null,
    page: Record<string, unknown> = {},
    repository: (dir?: string) => unknown = repositoryOf,
    picked: string | null = null,
  ) {
    send.mockImplementation(async (type: string, payload: { workingDir?: string }) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUEST:
          return { pullRequest, diff, activities: { values: activities }, builds: buildsPage, review: { key: 'PAY/odeme/42', state: 'done', review }, ...page };
        case MessageType.GET_BITBUCKET_REVIEWS: return { reviews: {} };
        case MessageType.GET_BITBUCKET_REPOSITORY:
          return { repository: repository(payload.workingDir) };
        case MessageType.OPEN_FOLDER_DIALOG: return { path: picked };
        case MessageType.SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH: return switched();
        default: return {};
      }
    });
  }

  function Where() {
    const location = useLocation();
    return <p data-testid="where">{location.pathname}{location.search}</p>;
  }

  function open() {
    const Query = makeQueryWrapper(createTestQueryClient());
    render(
      <MemoryRouter initialEntries={['/board']}>
        <Query>
          <Routes>
            <Route path="/board" element={<PullRequestView pullRequest={ref} onClose={() => {}} />} />
            <Route path="*" element={<Where />} />
          </Routes>
        </Query>
      </MemoryRouter>,
    );
  }

  it('puts the clone on the branch and opens a new chat there with the chosen comments', async () => {
    answers(() => ({ status: 'ok', branch: 'feature/şube', switched: 'switched', updated: false, ahead: 0, behind: 0 }));
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Fix in a chat (4)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    // Only the clone of this repository is offered.
    await waitFor(() => expect(within(dialog).getByRole('combobox', { name: 'Clone of the repository' }).textContent).toContain('C:/src/odeme'));
    expect(within(dialog).getByText('Resolved')).toBeTruthy();
    expect(within(dialog).getByText('4 of 7 chosen')).toBeTruthy();
    // Untick the general note.
    const general = within(dialog).getByText('Genel bir not.').closest('label')!;
    fireEvent.click(within(general).getByRole('checkbox'));
    fireEvent.change(within(dialog).getByRole('textbox', { name: 'Your note (optional)' }), { target: { value: 'Keep the API.' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start chat (3)' }));

    await waitFor(() => expect(screen.getByTestId('where').textContent).toContain('/sessions/new'));
    expect(screen.getByTestId('where').textContent).toContain(encodeURIComponent('C:/src/odeme'));
    const call = send.mock.calls.find(each => each[0] === MessageType.SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH)!;
    expect(call[1]).toEqual({ projectKey: 'PAY', slug: 'odeme', id: 42, workingDir: 'C:/src/odeme' });
    const first = takePendingFirstMessage('C:/src/odeme')!;
    expect(first.text).toContain("This folder is on the pull request's branch, feature/şube.");
    expect(first.text).toContain('## Comments (2)');
    expect(first.text).toContain('- Can: Adı da değişsin.');
    expect(first.text).toContain('> Hata yutuluyor.');
    expect(first.text).not.toContain('Genel bir not.');
    expect(first.text).toContain('## My note\nKeep the API.');
  }, 10_000);

  it('takes a clone whose address spells the project key in lower case, as the clone addresses of Bitbucket do', async () => {
    answers(() => ({ status: 'ok' }), null, {}, dir => (dir === 'C:/src/odeme' ? { projectKey: 'pay', slug: 'odeme' } : null));
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Fix in a chat (4)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    await waitFor(() => expect(within(dialog).getByRole('combobox', { name: 'Clone of the repository' }).textContent).toContain('C:/src/odeme'));
  }, 10_000);

  it('with no clone known offers one folder button, and takes the folder chosen there', async () => {
    localStorage.clear();
    let folder = 'D:/elsewhere/web';
    send.mockClear();
    answers(() => ({ status: 'ok' }), null, {}, dir => (dir === 'D:/kopya/odeme' ? { projectKey: 'pay', slug: 'odeme' } : dir === 'D:/elsewhere/web' ? { projectKey: 'WEB', slug: 'web' } : null));
    send.mockImplementation((original => async (type: string, payload: unknown) => (
      type === MessageType.OPEN_FOLDER_DIALOG ? { path: folder } : original(type, payload)
    ))(send.getMockImplementation()!));
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Fix in a chat (4)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    expect(within(dialog).queryByRole('combobox', { name: 'Clone of the repository' })).toBeNull();
    // Not a clone: said under the picker, and nothing is taken.
    fireEvent.click(within(dialog).getByRole('button', { name: 'Choose a folder...' }));
    expect((await within(dialog).findByRole('alert')).textContent).toContain('D:/elsewhere/web is not a clone of PAY/odeme');
    expect((within(dialog).getByRole('button', { name: 'Start chat (4)' }) as HTMLButtonElement).disabled).toBe(true);

    folder = 'D:/kopya/odeme';
    fireEvent.click(within(dialog).getByRole('button', { name: 'Choose a folder...' }));
    const picker = await within(dialog).findByRole('combobox', { name: 'Clone of the repository' });
    expect(picker.textContent).toContain('D:/kopya/odeme');
    expect(within(dialog).queryByRole('alert')).toBeNull();
    expect((within(dialog).getByRole('button', { name: 'Start chat (4)' }) as HTMLButtonElement).disabled).toBe(false);
    localStorage.clear();
  }, 10_000);

  it('opens from a failed build with only the builds ticked, and the chat starts on them', async () => {
    answers(() => ({ status: 'ok', branch: 'feature/şube', switched: 'current', updated: false, ahead: 0, behind: 0 }), { values: builds });
    open();
    const gate = await screen.findByRole('region', { name: 'Builds: details' });
    fireEvent.click(within(gate).getByRole('button', { name: 'Fix in a chat' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix the failed builds in a chat' });
    await waitFor(() => expect(within(dialog).getByRole('combobox', { name: 'Clone of the repository' }).textContent).toContain('C:/src/odeme'));
    expect(within(dialog).getByRole('region', { name: 'Failed builds' })).toBeTruthy();
    expect(within(dialog).getByText('1 of 8 chosen')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start chat (1)' }));
    await waitFor(() => expect(screen.getByTestId('where').textContent).toContain('/sessions/new'));
    const first = takePendingFirstMessage('C:/src/odeme')!;
    expect(first.text).toContain('## Failed builds (1)');
    expect(first.text).toContain('Build page: https://ci.example.com/41');
    expect(first.text).not.toContain('## Comments');
  }, 10_000);

  it('opens no chat when it was closed while the folder was put on the branch, and says where that left the folder', async () => {
    let answer: (value: unknown) => void = () => {};
    answers(() => new Promise(resolve => { answer = resolve; }));
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Fix in a chat (4)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    await waitFor(() => expect(within(dialog).getByRole('combobox', { name: 'Clone of the repository' }).textContent).toContain('C:/src/odeme'));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start chat (4)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH, expect.anything(), expect.anything()));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Fix comments in a chat' })).toBeNull());
    answer({ status: 'ok', branch: 'feature/şube', switched: 'switched', updated: false, ahead: 0, behind: 0 });
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(screen.queryByTestId('where')).toBeNull();
    expect(takePendingFirstMessage('C:/src/odeme')).toBeNull();
    expect(toasts).toHaveBeenCalledExactlyOnceWith('No chat was started, but C:/src/odeme is on the branch feature/şube now.');
  }, 10_000);

  it('stays open with git\'s words when the switch is refused, and can start without moving the folder', async () => {
    answers(() => { throw new Error('error: Your local changes would be overwritten by checkout'); });
    open();
    fireEvent.click(await screen.findByRole('button', { name: 'Fix in a chat (4)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    await waitFor(() => expect(within(dialog).getByRole('combobox', { name: 'Clone of the repository' }).textContent).toContain('C:/src/odeme'));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start chat (4)' }));
    expect((await within(dialog).findByRole('alert')).textContent).toContain('would be overwritten');
    expect(takePendingFirstMessage('C:/src/odeme')).toBeNull();

    fireEvent.click(within(dialog).getByRole('checkbox', { name: "Put the folder on the pull request's branch (feature/şube)" }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Start chat (4)' }));
    await waitFor(() => expect(screen.getByTestId('where').textContent).toContain('/sessions/new'));
    expect(send.mock.calls.filter(each => each[0] === MessageType.SWITCH_TO_BITBUCKET_PULL_REQUEST_BRANCH)).toHaveLength(1);
    expect(takePendingFirstMessage('C:/src/odeme')!.text).toContain('check that this folder is on it');
  }, 10_000);

  it('offers the fix where the feedback is: in the review\'s detail, beside the tabs with its count, and in the drafts\' foot bar', async () => {
    answers(() => ({ status: 'ok' }));
    open();
    const panel = await screen.findByRole('region', { name: 'Merge readiness' });
    // The review asks for changes, so its gate is open on arrival and offers the fix.
    const agent = within(panel).getByRole('region', { name: 'Agent review: details' });
    fireEvent.click(within(agent).getByRole('button', { name: 'Fix in a chat' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    expect(within(dialog).getByText('4 of 7 chosen')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Fix comments in a chat' })).toBeNull());
    // The row of tabs says how many the dialog ticks at first.
    const tabsRow = screen.getByRole('button', { name: 'Fix in a chat (4)' });
    expect(tabsRow).toBeEnabled();
    expect(tabsRow.getAttribute('title')).toBe("A new chat fixes the comments, review drafts and failed builds you pick, on this pull request's branch");

    // On the Review drafts tab the drafts carry their own way out in the foot bar: the panel is one
    // line, with no detail open, and the row of tabs has no fix button of its own.
    fireEvent.click(screen.getByRole('tab', { name: /^Review drafts/ }));
    const footer = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[data-fix-drafts]');
      expect(found).toBeTruthy();
      return found!;
    });
    const compact = screen.getByRole('region', { name: 'Merge readiness' });
    expect(compact.hasAttribute('data-compact')).toBe(true);
    expect(within(compact).queryByRole('region', { name: 'Agent review: details' })).toBeNull();
    expect(document.querySelector('[data-fix-open]')).toBeNull();
    // With no draft chosen, the bar offers every open draft, and the dialog ticks just those.
    expect(footer.textContent).toContain('Fix in a chat (1)');
    fireEvent.click(footer);
    const fromBar = await screen.findByRole('dialog', { name: 'Fix comments in a chat' });
    expect(within(fromBar).getByText('1 of 7 chosen')).toBeTruthy();
    expect(within(within(fromBar).getByText('Hata yutuluyor.').closest('label')!).getByRole('checkbox')).toBeChecked();
  }, 10_000);

  it('keeps the button beside the tabs off when there is nothing to fix', async () => {
    answers(() => ({ status: 'ok' }), null, { activities: { values: [] }, review: { key: 'PAY/odeme/42', state: 'none', review: null } });
    open();
    const button = await screen.findByRole('button', { name: 'Fix in a chat' });
    expect(button).toBeDisabled();
    expect(button.getAttribute('title')).toBe('This pull request has no comments or review drafts to fix.');
    expect(document.querySelector('[data-fix-review]')).toBeNull();
  }, 10_000);

  it('offers no fix on a pull request that is no longer open', async () => {
    answers(() => ({ status: 'ok' }), null, { pullRequest: { ...pullRequest, state: 'MERGED' } });
    open();
    expect(await screen.findByRole('region', { name: 'Merge readiness' })).toBeTruthy();
    // The review still asks for changes, and its detail opens, but there is nothing left to fix.
    fireEvent.click(screen.getByRole('button', { name: /^Agent review/ }));
    expect(screen.queryByRole('button', { name: /^Fix in a chat/ })).toBeNull();
  }, 10_000);
});
