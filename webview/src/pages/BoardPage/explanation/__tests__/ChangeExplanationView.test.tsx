import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType, type GitChangesExplanation, type GitChangesExplanationView } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), listeners: new Map<string, Set<(message: unknown) => void>>() }));
const subscribe = vi.hoisted(() => (type: string, listener: (message: unknown) => void) => {
  const all = bridge.listeners.get(type) ?? new Set();
  all.add(listener);
  bridge.listeners.set(type, all);
  return () => { all.delete(listener); };
});
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ isConnected: true, send: bridge.send, subscribe }) }));
vi.mock('react-hot-toast', () => ({ default: { error: vi.fn(), success: vi.fn() } }));

import { ChangeExplanationView } from '../ChangeExplanationView';
import { writingSteps } from '../ExplanationWriting';
import { EXPLANATION, WRITING } from './sample';

const FOLDER = 'C:/work/files';
const KEY = `${FOLDER}#thumbs`;
const CHANGE: GitChangesExplanation = {
  ...EXPLANATION, key: KEY, title: 'thumbs', author: undefined, commit: undefined, folder: 'files', root: FOLDER,
  from: 'thumbs', to: 'main', scope: 'branch', base: 'abc', tree: 'def', withheld: ['.env'],
};
const NONE: GitChangesExplanationView = { key: KEY, state: 'none', explanation: null };
const DONE: GitChangesExplanationView = { key: KEY, state: 'done', explanation: CHANGE };

function core(view: GitChangesExplanationView, more: Record<string, unknown> = {}) {
  const answers: Record<string, unknown> = {
    [MessageType.GET_GIT_CHANGES_EXPLANATION]: { explanation: view, root: FOLDER, folder: 'files', branch: 'thumbs' },
    [MessageType.GET_GIT_BRANCHES]: { status: 'ok', current: 'thumbs', base: 'main', branches: ['main', 'thumbs', 'release/2'] },
    [MessageType.CHECK_GIT_CHANGES_EXPLANATION]: { status: 'ok', current: true },
    ...more,
  };
  bridge.send.mockImplementation(async (type: string) => answers[type] ?? {});
}
const push = (view: GitChangesExplanationView) => act(() => {
  bridge.listeners.get(MessageType.GIT_CHANGES_EXPLANATION_CHANGED)?.forEach(listener => listener({ payload: view }));
});
const sent = (type: string) => bridge.send.mock.calls.filter(call => call[0] === type).map(call => call[1] as Record<string, unknown>);
function show() {
  const Query = makeQueryWrapper(createTestQueryClient());
  return render(<Query><ChangeExplanationView folder={FOLDER} onClose={() => {}} /></Query>);
}
const page = () => document.querySelector<HTMLElement>('[data-explanation]')!;

beforeEach(async () => {
  localStorage.clear();
  bridge.send.mockReset();
  bridge.listeners.clear();
  await i18n.changeLanguage('en');
  await i18n.loadNamespaces(['explanation', 'board']);
});
afterEach(cleanup);

describe('the explanation of a development without a pull request', () => {
  it('starts with everything on the branch, against the branch it left', async () => {
    core(NONE, { [MessageType.EXPLAIN_GIT_CHANGES]: { status: 'started', explanation: { ...WRITING, key: KEY, explanation: null, step: 'change' } } });
    show();
    const base = await screen.findByRole('combobox', { name: 'Compared with' });
    expect(offeredOptions(base).map(option => option.value)).toEqual(['main', 'release/2']);
    fireEvent.click(screen.getByRole('button', { name: 'Explain' }));
    await waitFor(() => expect(sent(MessageType.EXPLAIN_GIT_CHANGES)).toHaveLength(1));
    expect(sent(MessageType.EXPLAIN_GIT_CHANGES)[0]).toMatchObject({ workingDir: FOLDER, scope: 'branch', base: 'main', language: 'English' });
    // What is being done is said in the words of a change, not of a pull request.
    await waitFor(() => expect(page().textContent).toContain('Reading what changed'));
    expect(page().textContent).not.toMatch(/pull request|Bitbucket|Fetching/);
  });

  it('explains only what is not committed, or against another branch, when it is chosen', async () => {
    core(NONE);
    show();
    chooseValue(await screen.findByRole('combobox', { name: 'Compared with' }), 'release/2');
    fireEvent.click(screen.getByRole('button', { name: 'Explain' }));
    await waitFor(() => expect(sent(MessageType.EXPLAIN_GIT_CHANGES)).toHaveLength(1));
    expect(sent(MessageType.EXPLAIN_GIT_CHANGES)[0]).toMatchObject({ scope: 'branch', base: 'release/2' });
    await waitFor(() => expect(screen.getByRole('button', { name: 'Explain' })).toBeEnabled());
    chooseValue(screen.getByRole('combobox', { name: 'What to explain' }), 'uncommitted');
    expect(screen.queryByRole('combobox', { name: 'Compared with' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Explain' }));
    await waitFor(() => expect(sent(MessageType.EXPLAIN_GIT_CHANGES)).toHaveLength(2));
    expect(sent(MessageType.EXPLAIN_GIT_CHANGES)[1]).toMatchObject({ scope: 'uncommitted', base: undefined });
  });

  it('shows the parts as they come, names what was not read, and nothing of another branch', async () => {
    core({ ...WRITING, key: KEY, explanation: null, step: 'overview' });
    show();
    await waitFor(() => expect(page().textContent).toContain('Writing the overview'));
    push({ key: 'C:/work/other#main', state: 'done', explanation: { ...CHANGE, key: 'C:/work/other#main' } });
    expect(within(page()).queryByRole('heading', { level: 1, name: EXPLANATION.parts.overview!.headline })).toBeNull();
    push(DONE);
    expect(await within(page()).findByRole('heading', { level: 1, name: EXPLANATION.parts.overview!.headline })).toBeInTheDocument();
    expect(page().textContent).toContain('files · thumbs → main');
    expect(page().textContent).toMatch(/not read, because they may hold secrets.*\.env/);
  });

  it('says when the files are no longer the explained ones, and asks with the folder', async () => {
    core(DONE, { [MessageType.CHECK_GIT_CHANGES_EXPLANATION]: { status: 'ok', current: false } });
    show();
    await waitFor(() => expect(page().querySelector('[data-explain-stale]')?.textContent).toContain('The files have changed since this was written.'));
    fireEvent.change(within(page()).getByRole('textbox'), { target: { value: 'Why?' } });
    fireEvent.click(within(page()).getByRole('button', { name: 'Ask' }));
    await waitFor(() => expect(sent(MessageType.ASK_GIT_CHANGES_EXPLANATION)).toHaveLength(1));
    expect(sent(MessageType.ASK_GIT_CHANGES_EXPLANATION)[0]).toMatchObject({ workingDir: FOLDER, question: 'Why?' });
    // Explained anew it starts with the choices this one was written with.
    fireEvent.click(within(page()).getByRole('button', { name: 'Explain again' }));
    expect(await screen.findByRole('combobox', { name: 'Compared with' })).toHaveValue('main');
  });

  it('has steps of its own', () => {
    const view: GitChangesExplanationView = { key: KEY, state: 'explaining', explanation: null, wanted: ['overview'], step: 'checkout' };
    expect(writingSteps(view, 'change').map(each => each.step)).toEqual(['change', 'checkout', 'overview']);
    expect(writingSteps({ ...view, source: 'model', step: 'overview' }, 'change').map(each => each.step)).toEqual(['change', 'overview']);
  });
});
