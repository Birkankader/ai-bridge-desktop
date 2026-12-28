import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType, type BitbucketExplanationView } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), listeners: new Map<string, Set<(message: unknown) => void>>() }));
const subscribe = vi.hoisted(() => (type: string, listener: (message: unknown) => void) => {
  const all = bridge.listeners.get(type) ?? new Set();
  all.add(listener);
  bridge.listeners.set(type, all);
  return () => { all.delete(listener); };
});
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send: bridge.send, subscribe }) }));
vi.mock('@/hooks/useProjectsList', () => ({
  useProjectsList: () => ({ projects: [], projectMeta: [], isLoading: false }),
  displayNameOf: (project: { name: string }) => project.name,
}));
const toasts = vi.hoisted(() => ({ error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toasts }));

import { PullRequestsTab } from '../../PullRequestsTab';
import { PullRequestView } from '../../PullRequestView';
import { ExplanationView } from '../ExplanationView';
import { DONE, EXPLANATION, WRITING } from './sample';

const ref = { projectKey: 'ACME', slug: 'files', id: 7 };
const pullRequest = {
  id: 7, title: 'Make thumbnails in the process', state: 'MERGED',
  fromRef: { displayId: 'feature/thumbnails', latestCommit: EXPLANATION.commit }, toRef: { displayId: 'main' },
  links: { self: [{ href: 'https://bitbucket.example.com/pr/7' }] },
};
const NONE: BitbucketExplanationView = { key: 'ACME/files/7', state: 'none', explanation: null };

/** The core: what it answers to a message, by the message's type; anything else is `{}`. */
function core(view: BitbucketExplanationView, more: Record<string, unknown> = {}) {
  const answers: Record<string, unknown> = {
    [MessageType.GET_BITBUCKET_EXPLANATION]: { explanation: view },
    [MessageType.GET_BITBUCKET_PULL_REQUEST]: { pullRequest, diff: { diffs: [] }, activities: { values: [] } },
    [MessageType.GET_BITBUCKET_REVIEWS]: { reviews: {}, autoReview: false },
    [MessageType.GET_BITBUCKET_PULL_REQUESTS]: { values: [] },
    ...more,
  };
  bridge.send.mockImplementation(async (type: string) => {
    const answer = answers[type] ?? {};
    if (answer instanceof Error) throw answer;
    return answer;
  });
}
const push = (view: BitbucketExplanationView) => act(() => {
  bridge.listeners.get(MessageType.BITBUCKET_EXPLANATION_CHANGED)?.forEach(listener => listener({ payload: view }));
});
const sent = (type: string) => bridge.send.mock.calls.filter(call => call[0] === type).map(call => call[1] as Record<string, unknown>);

function show(onShowInDiff?: Parameters<typeof ExplanationView>[0]['onShowInDiff']) {
  const Query = makeQueryWrapper(createTestQueryClient());
  return render(<MemoryRouter><Query><ExplanationView pullRequest={ref} onClose={() => {}} onShowInDiff={onShowInDiff} /></Query></MemoryRouter>);
}
const page = () => document.querySelector<HTMLElement>('[data-explanation]')!;
// The page's code is loaded when it is first opened, so it may not be there yet.
const heading = (name: string | RegExp, level = 1) => waitFor(() => within(page()).getByRole('heading', { level, name }));
const openChapter = (id: string) => fireEvent.click(page().querySelector(`[data-explain-chapter="${id}"]`)!);

beforeEach(async () => {
  localStorage.clear();
  bridge.send.mockReset();
  bridge.listeners.clear();
  toasts.error.mockReset();
  toasts.success.mockReset();
  await i18n.changeLanguage('en');
  await i18n.loadNamespaces(['explanation', 'board']);
});
afterEach(cleanup);

describe('having a pull request explained', () => {
  it('asks for it in the language of the app, with what the user wants to understand', async () => {
    core(NONE, { [MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST]: { status: 'started', explanation: { ...NONE, state: 'explaining', step: 'pullRequest', wanted: WRITING.wanted } } });
    show();
    await heading('Have this pull request explained');
    fireEvent.change(screen.getByRole('textbox', { name: /above all/ }), { target: { value: ' Why not a process? ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Explain' }));
    await heading(/^Explaining/);
    expect(sent(MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST)).toEqual([{ ...ref, language: 'English', focus: 'Why not a process?' }]);

    // The parts appear as the core writes them.
    push(WRITING);
    await heading(EXPLANATION.parts.overview!.headline);
    expect(page().querySelector('[data-explain-chapter="flow:A picture cannot be read"]')?.getAttribute('data-state')).toBe('writing');
    openChapter('quiz');
    expect(within(page()).getByText('This chapter comes after the ones being written.')).toBeTruthy();
    push(DONE);
    await waitFor(() => expect(within(page()).getAllByRole('button', { name: 'Check my answer' })).toHaveLength(1));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
  });

  it('says why the last run failed, and stops a run', async () => {
    core({ ...NONE, state: 'failed', error: 'The model gave no answer.' });
    show();
    expect((await screen.findByRole('alert')).textContent).toBe('The explanation could not be written: The model gave no answer.');
    push({ ...WRITING, explanation: null, step: 'fetch' });
    expect((await screen.findByText('Fetching the branch')).closest('li')?.getAttribute('data-state')).toBe('now');
    expect(screen.getByText('Reading the pull request').closest('li')?.getAttribute('data-state')).toBe('done');
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    await waitFor(() => expect(sent(MessageType.STOP_BITBUCKET_EXPLANATION)).toEqual([ref]));
  });

  it('writes one missing chapter alone', async () => {
    const { overview, concepts } = EXPLANATION.parts;
    core({ ...DONE, explanation: { ...EXPLANATION, parts: { overview, concepts }, missing: { quiz: 'stopped', flows: 'stopped', decisions: 'The answer was cut.' } } });
    show();
    await heading(overview!.headline);
    openChapter('decisions');
    expect(within(page()).getByText('The answer was cut.')).toBeTruthy();
    openChapter('quiz');
    expect(within(page()).getByText('This chapter was not written, because the explanation was stopped.')).toBeTruthy();
    fireEvent.click(within(page()).getByRole('button', { name: 'Write this chapter' }));
    await waitFor(() => expect(sent(MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST)).toEqual([{ ...ref, language: 'English', parts: ['quiz'] }]));
  });

  it('says that the branch moved on, and explains it again from there', async () => {
    core({ ...DONE, explanation: { ...EXPLANATION, commit: 'ffff', focus: 'The memory' } });
    show();
    fireEvent.click(await within(await screen.findByText('The branch has new commits since this was written.').then(text => text.closest('p')!)).findByRole('button', { name: 'Explain again' }));
    await heading('Explain it again');
    expect((screen.getByRole('textbox', { name: /above all/ }) as HTMLTextAreaElement).value).toBe('The memory');
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await heading(EXPLANATION.parts.overview!.headline);
    expect(sent(MessageType.EXPLAIN_BITBUCKET_PULL_REQUEST)).toEqual([]);
  });
});

describe('reading an explanation', () => {
  it('goes from chapter to chapter, remembers what was read, and opens a flow from the overview', async () => {
    core(DONE);
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    expect(within(page()).getByText('0 of 6 chapters read')).toBeTruthy();
    // What the model named and the code does not have stands with what is not certain.
    expect(within(page()).getByText(/One place in the code that the model named is not there/).closest('section')?.textContent).toContain('Whether old PNG thumbnails are removed');
    fireEvent.click(within(page()).getByRole('button', { name: 'Next: What to know first' }));
    await heading('What to know first');
    expect(within(page()).getByText('1 of 6 chapters read')).toBeTruthy();
    openChapter('overview');
    fireEvent.click(page().querySelector('[data-explain-door="A picture is uploaded"]')!);
    await heading('A picture is uploaded');

    cleanup();
    show();
    expect(await screen.findByText('1 of 6 chapters read')).toBeTruthy();
  });

  it('walks through a flow with its code as it is and as it was, and a line opens in the diff', async () => {
    core(DONE);
    const inDiff = vi.fn();
    show(inDiff);
    await heading(EXPLANATION.parts.overview!.headline);
    openChapter('flow:A picture is uploaded');
    await heading('A picture is uploaded');
    const steps = within(page()).getByRole('list', { name: 'Steps' });
    await heading(/The upload is saved/, 2);
    fireEvent.keyDown(steps, { key: 'ArrowDown' });
    await heading(/The size is checked/, 2);
    expect(within(page()).queryByRole('tablist')).toBeNull();
    fireEvent.click(within(page()).getByRole('button', { name: 'Next step' }));
    await heading(/The picture is resized/, 2);
    expect(within(page()).getByText('A large JPEG is read at a smaller scale. This is where most of the time is saved.')).toBeTruthy();
    fireEvent.click(within(page()).getByRole('button', { name: 'Show in the diff' }));
    expect(inDiff).toHaveBeenCalledWith({ path: 'src/images/thumbnail.py', line: 44, side: 'new' });

    fireEvent.click(within(page()).getByRole('tab', { name: 'Before' }));
    expect(page().querySelectorAll('[data-explain-code]')).toHaveLength(1);
    expect(page().querySelector('[data-explain-code]')?.getAttribute('data-side')).toBe('old');
    fireEvent.click(within(page()).getByRole('tab', { name: 'Both' }));
    expect(page().querySelectorAll('[data-explain-code]')).toHaveLength(2);
  });

  it('answers a question at the step it is asked at', async () => {
    core(DONE);
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    openChapter('flow:A picture is uploaded');
    // The one asked here before stands above the box.
    expect(await within(page()).findByText('No. Nothing in the change does it.')).toBeTruthy();
    fireEvent.click(page().querySelector('[data-explain-step="2"]')!);
    const box = within(page()).getByRole('textbox', { name: 'Your question on this chapter' });
    fireEvent.change(box, { target: { value: 'Which sizes?' } });
    fireEvent.keyDown(box, { key: 'Enter' });
    await waitFor(() => expect(sent(MessageType.ASK_BITBUCKET_EXPLANATION)).toEqual([
      { ...ref, language: 'English', question: 'Which sizes?', place: 'flow › A picture is uploaded › step 2: The size is checked' },
    ]));
  });

  it('keeps a question whose answer failed', async () => {
    core(DONE, { [MessageType.ASK_BITBUCKET_EXPLANATION]: new Error('The gateway is busy.') });
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    const box = within(page()).getByRole<HTMLTextAreaElement>('textbox', { name: 'Your question on this chapter' });
    fireEvent.change(box, { target: { value: 'Which sizes?' } });
    fireEvent.click(within(page()).getByRole('button', { name: 'Ask' }));
    expect((await screen.findByRole('alert')).textContent).toBe('The gateway is busy.');
    expect(box.value).toBe('Which sizes?');
  });
});

describe('checking oneself', () => {
  it('says at once whether a choice is right and why, and remembers it', async () => {
    core(DONE);
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    openChapter('quiz');
    fireEvent.click(within(page()).getByRole('button', { name: 'The exit code is checked' }));
    expect(within(page()).getByText('There is no process any more.')).toBeTruthy();
    expect(within(page()).getByText('The queue tries the job again.')).toBeTruthy();
    expect(within(page()).getByText('0 right, 1 of 2 answered')).toBeTruthy();
    fireEvent.click(within(page()).getByRole('button', { name: 'Try again' }));
    fireEvent.click(within(page()).getByRole('button', { name: 'An error is raised in the worker' }));
    expect(within(page()).getByText('1 right, 1 of 2 answered')).toBeTruthy();
  });

  it('has an answer in the reader\'s own words judged', async () => {
    core(DONE, { [MessageType.ASK_BITBUCKET_EXPLANATION]: { status: 'ok', verdict: 'partly', feedback: 'The scale is missing.' } });
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    openChapter('quiz');
    fireEvent.change(within(page()).getByRole('textbox', { name: 'Your answer' }), { target: { value: 'No program starts.' } });
    fireEvent.click(within(page()).getByRole('button', { name: 'Check my answer' }));
    expect(await screen.findByText('Partly right')).toBeTruthy();
    expect(screen.getByText('The scale is missing.')).toBeTruthy();
    const open = EXPLANATION.parts.quiz!.questions![1];
    expect(sent(MessageType.ASK_BITBUCKET_EXPLANATION)).toEqual([
      { ...ref, language: 'English', exercise: { question: open.question, expected: 'expected' in open ? open.expected : '', answer: 'No program starts.' } },
    ]);
  });
});

describe('what can be done with an explanation', () => {
  it('is saved as one HTML file and deleted after a question', async () => {
    core(DONE, {
      [MessageType.EXPORT_BITBUCKET_EXPLANATION]: { status: 'saved', path: 'C:/out/files-7.html' },
      [MessageType.DELETE_BITBUCKET_EXPLANATION]: { status: 'ok', explanation: NONE },
    });
    show();
    await heading(EXPLANATION.parts.overview!.headline);
    fireEvent.click(screen.getByRole('button', { name: 'Save as a file' }));
    await waitFor(() => expect(toasts.success).toHaveBeenCalledWith('Saved: C:/out/files-7.html'));
    const [file] = sent(MessageType.EXPORT_BITBUCKET_EXPLANATION);
    expect(file.fileName).toBe('files-7-explanation');
    expect(file.html).toMatch(/^<!DOCTYPE html>/);

    fireEvent.click(screen.getByRole('button', { name: 'More' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete this explanation' }));
    expect(sent(MessageType.DELETE_BITBUCKET_EXPLANATION)).toEqual([]);
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    await heading('Have this pull request explained');
    expect(sent(MessageType.DELETE_BITBUCKET_EXPLANATION)).toEqual([ref]);
  });
});

describe('where it opens from', () => {
  const Query = () => makeQueryWrapper(createTestQueryClient());

  it('is the pull request itself, and a line goes back to its diff', async () => {
    core(DONE);
    const Wrapper = Query();
    render(<MemoryRouter><Wrapper><PullRequestView pullRequest={ref} onClose={() => {}} initialTab="activity" /></Wrapper></MemoryRouter>);
    fireEvent.click(await screen.findByRole('button', { name: 'Read the explanation' }));
    await heading(EXPLANATION.parts.overview!.headline);
    openChapter('flow:A picture is uploaded');
    fireEvent.click(page().querySelector('[data-explain-step="3"]')!);
    fireEvent.click(within(page()).getByRole('button', { name: 'Show in the diff' }));
    await waitFor(() => expect(document.querySelector('[data-explanation]')).toBeNull());
    expect(screen.getByRole('tab', { name: /Changes/ }).getAttribute('aria-selected')).toBe('true');
  });

  it('is the tab too: by the address of any pull request, and from the ones explained before', async () => {
    const summary = { key: 'ACME/files/7', title: EXPLANATION.title, author: 'Deniz Example', commit: EXPLANATION.commit, explainedAt: EXPLANATION.explainedAt, headline: EXPLANATION.parts.overview!.headline };
    core(NONE, { [MessageType.GET_BITBUCKET_EXPLANATIONS]: { explanations: [summary, { key: 'ACME/web/2', title: 'Another one' }] } });
    const Wrapper = Query();
    render(<MemoryRouter><Wrapper><PullRequestsTab connected url="https://bitbucket.example.com" /></Wrapper></MemoryRouter>);
    expect(await screen.findByRole('button', { name: /Another one/ })).toBeTruthy();

    const search = screen.getByRole('textbox', { name: /pull request/i });
    fireEvent.change(search, { target: { value: 'thumbnails' } });
    expect(screen.queryByRole('button', { name: /Another one/ })).toBeNull();
    expect(screen.getByRole('button', { name: /Make thumbnails in the process/ })).toBeTruthy();

    fireEvent.change(search, { target: { value: 'https://bitbucket.example.com/projects/ACME/repos/files/pull-requests/7/diff' } });
    const named = document.querySelector<HTMLElement>('[data-pr-named="ACME/files #7"]')!;
    fireEvent.click(within(named).getByRole('button', { name: 'Explain' }));
    await heading('Have this pull request explained');
  });
});
