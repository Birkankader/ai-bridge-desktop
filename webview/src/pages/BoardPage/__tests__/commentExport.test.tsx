import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { i18n } from '@/i18n';
import { MessageType, type BitbucketActivity, type BitbucketDiff, type BitbucketPullRequest } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send, subscribe: () => () => {} }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { commentDocument, exportEntries } from '../commentExport';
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
    comment: { id: 10, text: 'Bu satır ığdır değişkenini boş bırakıyor.', author: { name: 'ali', displayName: 'Ali Şen' }, createdDate: Date.UTC(2026, 10, 20, 9, 30),
      comments: [{ id: 11, text: 'Düzelttim.', author: { name: 'ayse', displayName: 'Ayşe Yılmaz' }, createdDate: Date.UTC(2026, 10, 20, 10) }] },
  },
  { id: 2, action: 'APPROVED' },
  { id: 3, action: 'COMMENTED', comment: { id: 20, text: 'Genel bir not.', author: { name: 'can' } } },
];
const review: Review = {
  source: 'model', agent: null, summary: 'İki sorun.', score: 64, verdict: 'changes', reviewedAt: '2026-11-21T08:00:00Z',
  drafts: [
    { id: 1, draftId: 0, text: 'Hata yutuluyor.', severity: 'bug', anchor: { path: 'src/ödeme.rs', line: 30 }, selected: false, posted: false },
    { id: 2, draftId: 1, text: 'Adı değiştirin.', severity: 'nit', selected: false, posted: true },
  ],
};

beforeEach(async () => {
  send.mockReset();
  toasts.success.mockReset();
  resetReviews();
  await i18n.changeLanguage('en');
});
afterEach(cleanup);

describe('what the PDF export offers and writes', () => {
  it('lists every comment with its replies under it on the thread\'s line, then the drafts', () => {
    const entries = exportEntries(activities, review, 'AI Bridge review');
    expect(entries.map(entry => [entry.id, entry.depth, entry.path ?? null, entry.line ?? null])).toEqual([
      ['comment:10', 0, 'src/ödeme.rs', 12],
      ['comment:11', 1, 'src/ödeme.rs', 12],
      ['comment:20', 0, null, null],
      ['draft:1', 0, 'src/ödeme.rs', 30],
      ['draft:2', 0, null, null],
    ]);
    expect(entries[2].author).toBe('can');
    expect(entries[3]).toMatchObject({ author: 'AI Bridge review', severity: 'bug', date: '2026-11-21T08:00:00Z' });
  });

  it('lists a reply once when Bitbucket gives it as an activity of its own too, and keeps one whose comment is not on the page', () => {
    const reply = activities[0].comment!.comments![0];
    const page: BitbucketActivity[] = [
      { id: 9, action: 'COMMENTED', commentAction: 'REPLIED', comment: { id: 90, text: 'To an older comment', author: { name: 'can' } } },
      { id: 8, action: 'COMMENTED', commentAction: 'REPLIED', comment: reply },
      ...activities,
    ];
    expect(exportEntries(page, null, 'r').map(entry => entry.id)).toEqual(['comment:90', 'comment:10', 'comment:11', 'comment:20']);
  });

  it('writes only the chosen ones, each with its author, date, place and severity, in Turkish', async () => {
    await i18n.changeLanguage('tr');
    const entries = exportEntries(activities, review, 'AI Bridge incelemesi');
    const { fileName, document } = commentDocument({
      t: i18n.getFixedT('tr', 'board'), language: 'tr', ref, pullRequest, url: 'https://bitbucket.example.com/pr/42', review, entries,
      chosen: new Set(['comment:11', 'draft:1', 'draft:2']), now: new Date(Date.UTC(2026, 10, 23, 12)),
    });
    expect(fileName).toBe('odeme-PR-42-yorumlar');
    expect(document.title).toBe('Ödeme akışında İş kuralı');
    expect(document.pageLabel).toBe('Sayfa {page} / {pages}');
    const facts = Object.fromEntries(document.facts.map(fact => [fact.label, fact.value]));
    expect(facts).toMatchObject({
      'Proje / depo': 'PAY/odeme',
      'Pull request': '#42',
      'Dallar': 'feature/şube dalından main dalına',
      'Yazar': 'Ayşe Yılmaz',
      'Bağlantı': 'https://bitbucket.example.com/pr/42',
      'Uygulamanın inceleme puanı': '64/100',
    });
    expect(facts['Dışa aktarma tarihi']).toBeTruthy();
    expect(document.sections.map(section => section.heading)).toEqual(['Bitbucket yorumları (1)', 'İnceleme taslakları (2)']);
    const [reply] = document.sections[0].items;
    expect(reply).toMatchObject({ author: 'Ayşe Yılmaz', text: 'Düzelttim.', depth: 1 });
    expect(reply.details).toContain('src/ödeme.rs, satır 12');
    const [bug, nit] = document.sections[1].items;
    expect(bug.details).toEqual(expect.arrayContaining(['src/ödeme.rs, satır 30', `Ciddiyet: ${i18n.getFixedT('tr', 'board')('review.severity.bug')}`]));
    expect(nit.details).toEqual(expect.arrayContaining(["Pull request'in geneli", "Bitbucket'a gönderildi"]));
  });

  it('leaves out a section with nothing chosen, and the score when no draft is chosen', () => {
    const entries = exportEntries(activities, review, 'AI Bridge review');
    const { document } = commentDocument({
      t: i18n.getFixedT('en', 'board'), language: 'en', ref, pullRequest, url: null, review, entries,
      chosen: new Set(['comment:10']), now: new Date(),
    });
    expect(document.sections.map(section => section.heading)).toEqual(['Bitbucket comments (1)']);
    expect(document.facts.some(fact => fact.label === "The app's review score")).toBe(false);
    expect(document.facts.some(fact => fact.label === 'Link')).toBe(false);
  });
});

describe('exporting from the pull request page', () => {
  function answers(exported: unknown) {
    send.mockImplementation(async (type: string) => {
      switch (type) {
        case MessageType.GET_BITBUCKET_PULL_REQUEST: return { pullRequest, diff, activities: { values: activities } };
        case MessageType.GET_BITBUCKET_REVIEWS: return { reviews: {} };
        case MessageType.EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS: return exported;
        default: return {};
      }
    });
  }

  function open() {
    const Query = makeQueryWrapper(createTestQueryClient());
    render(<MemoryRouter><Query><PullRequestView pullRequest={ref} onClose={() => {}} /></Query></MemoryRouter>);
  }

  it('ticks everything at first, lets the user choose, and sends only the chosen comments', async () => {
    answers({ status: 'saved', path: 'C:/out/odeme.pdf' });
    open();
    // The export is in the header's ⋯ menu.
    fireEvent.click(await screen.findByRole('button', { name: 'More actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Export comments' }));
    const dialog = await screen.findByRole('dialog', { name: 'Export comments as PDF' });
    expect(within(dialog).getByText('3 of 3 chosen')).toBeTruthy();

    fireEvent.click(within(dialog).getByRole('button', { name: 'Select none' }));
    const exportButton = within(dialog).getByRole('button', { name: 'Export as PDF (0)' });
    expect(exportButton).toBeDisabled();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Select all' }));
    expect(within(dialog).getByText('3 of 3 chosen')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Select none' }));

    const boxes = within(dialog).getAllByRole('checkbox');
    fireEvent.click(boxes[1]);
    fireEvent.click(within(dialog).getByRole('button', { name: 'Export as PDF (1)' }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('Saved: C:/out/odeme.pdf'));
    const call = send.mock.calls.find(each => each[0] === MessageType.EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS)!;
    expect(call[2]).toEqual({ timeout: expect.any(Number) });
    const { fileName, document } = call[1] as { fileName: string; document: { sections: Array<{ heading: string; items: Array<{ text: string }> }> } };
    expect(fileName).toBe('odeme-PR-42-comments');
    expect(document.sections).toHaveLength(1);
    expect(document.sections[0].items.map(item => item.text)).toEqual(['Düzelttim.']);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Export comments as PDF' })).toBeNull());
  }, 10_000);

  it('stays open when the save dialog is cancelled, and says why a save failed', async () => {
    answers({ status: 'cancelled' });
    open();
    // The export is in the header's ⋯ menu.
    fireEvent.click(await screen.findByRole('button', { name: 'More actions' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Export comments' }));
    const dialog = await screen.findByRole('dialog', { name: 'Export comments as PDF' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Export as PDF (3)' }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.EXPORT_BITBUCKET_PULL_REQUEST_COMMENTS, expect.anything(), expect.anything()));
    expect(screen.getByRole('dialog', { name: 'Export comments as PDF' })).toBeTruthy();
    expect(toasts.success).not.toHaveBeenCalled();

    answers({ status: 'error', error: 'Access is denied.' });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Export as PDF (3)' }));
    expect((await within(dialog).findByRole('alert')).textContent).toBe('Access is denied.');
  }, 10_000);
});
