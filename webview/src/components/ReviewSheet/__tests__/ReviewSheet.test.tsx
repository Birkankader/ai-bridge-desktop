/**
 * The review sheet as a user meets it: opened over the shell, answered, closed.
 *
 * What is asserted is what goes over the wire (the ranges kept, the reason sent
 * with a refusal) and what a keyboard or screen-reader user relies on (the
 * panel, Escape, focus), not how the cards are laid out.
 */
import { describe, it, expect, vi, beforeAll, beforeEach } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { parseDiffFromFile } from '@pierre/diffs';
import type { LoadedMessageDto } from '@/types';
import en from '@/i18n/locales/en/review.json';
import { changeBlocksOf, blockToAcceptedRange } from '@/pages/DiffPage/changeBlocks';

type Opts = Record<string, unknown> | undefined;

const flat = new Map<string, string>();
(function walk(node: Record<string, unknown>, prefix = '') {
  for (const [key, value] of Object.entries(node)) {
    if (typeof value === 'string') flat.set(prefix + key, value);
    else walk(value as Record<string, unknown>, `${prefix}${key}.`);
  }
})(en as Record<string, unknown>);

/** The English catalog, with interpolation and the one/other plural, so assertions read as the user sees it. */
const t = (key: string, options?: Opts) => {
  const count = options?.count as number | undefined;
  const raw = flat.get(key) ?? (count === undefined ? undefined : flat.get(`${key}_${count === 1 ? 'one' : 'other'}`)) ?? key;
  return raw.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(options?.[name] ?? ''));
};
vi.mock('@/i18n', () => ({ useTranslation: () => ({ t }) }));

const toastError = vi.hoisted(() => vi.fn());
vi.mock('react-hot-toast', () => ({ default: { error: toastError } }));

const getDiffPreview = vi.fn();
const resolveDiff = vi.fn();
const deny = vi.fn();
const refreshDiffPreview = vi.fn();
const api = { tools: { getDiffPreview, resolveDiff, deny, refreshDiffPreview } };
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));

let messages: LoadedMessageDto[] = [];
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamMessages: () => messages }));

const bridgeListeners = new Map<string, (message: { payload?: Record<string, unknown> }) => void>();
vi.mock('@/api/bridge/BridgeClient', () => ({
  getBridgeClient: () => ({
    subscribe: (type: string, cb: (message: { payload?: Record<string, unknown> }) => void) => {
      bridgeListeners.set(type, cb);
      return () => bridgeListeners.delete(type);
    },
  }),
}));

// The editable renderer has its own package; here it only has to appear.
vi.mock('@/pages/ChatPage/ReviewDiffSurface', () => ({ default: () => <div data-testid="edit-surface" /> }));

// Opening a file goes through the host adapter; there is no editor in a test.
const openFile = vi.hoisted(() => vi.fn());
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openFile }) }));
vi.mock('@/pages/ChatPage/performance/MessageMarkdown', () => ({
  MessageMarkdown: ({ content }: { content: string }) => <div data-testid="final-document">{content}</div>,
}));

import { ReviewSheetHost, useReviewSheet } from '..';
import { dispatchReviewCommand } from '../reviewShortcuts';
import { isReviewSheetOpen, resetReviewSheet } from '../reviewSheetStore';

const lines = (count: number) => Array.from({ length: count }, (_, i) => `line ${i + 1}`);
const file = (rows: string[]) => rows.map((row) => `${row}\n`).join('');

/** Two changes far enough apart to be two blocks. */
const OLD = file(lines(30));
const NEW = file(lines(30).map((row, i) => (i === 4 || i === 24 ? `${row} CHANGED` : row)));

const preview = (path = '/repo/src/cart.ts', overrides: Record<string, unknown> = {}) => ({
  filePath: path,
  oldContent: OLD,
  newContent: NEW,
  toolName: 'Edit',
  hunks: [],
  sessionId: 'sess-1',
  controlRequestId: 'ctrl-1',
  ...overrides,
});

const blocks = changeBlocksOf(parseDiffFromFile({ name: 'cart.ts', contents: OLD }, { name: 'cart.ts', contents: NEW }));

const assistant = (id: string, name: string, input: Record<string, unknown>) =>
  ({ type: 'assistant', message: { role: 'assistant', content: [{ type: 'tool_use', id, name, input }] } }) as unknown as LoadedMessageDto;

function mountSheet() {
  return render(
    <>
      <div data-app-shell>
        <button type="button">composer</button>
      </div>
      <ReviewSheetHost />
    </>,
  );
}

const open = (action: () => void) => act(() => action());

/**
 * The stepper's position as it is on screen. Every proposal keeps its own pane (hidden when it is not
 * the one on screen, so its picks survive stepping), and each has a header, so a plain text query
 * finds one per pane; this reads only the visible one.
 */
const position = () =>
  screen
    .getAllByText(/^\d+ \/ \d+$/)
    .filter((el) => !el.closest('[hidden]'))
    .map((el) => el.textContent);
const noStepper = () => screen.queryAllByText(/^\d+ \/ \d+$/).filter((el) => !el.closest('[hidden]')).length === 0;
const sheet = () => screen.findByRole('complementary', {}, { timeout: 4000 });

// The sheet's body is a lazy chunk; load it once up front so a slow first import
// (a cold cache, a busy machine) is not mistaken for a sheet that never opens.
beforeAll(async () => {
  await import('../ReviewSheetFrame');
}, 20000);

beforeEach(() => {
  resetReviewSheet();
  bridgeListeners.clear();
  toastError.mockReset();
  getDiffPreview.mockReset().mockImplementation(async (id: string) => (id === 'toolu_1' ? preview() : null));
  resolveDiff.mockReset().mockResolvedValue({ outcome: 'answered' });
  // Opening a review asks whether its base moved; here nothing is left to say.
  refreshDiffPreview.mockReset().mockResolvedValue({ outcome: 'unknown', preview: null });
  deny.mockReset().mockResolvedValue({ status: 'resolved' });
  messages = [];
});

describe('opening and closing', () => {
  it('draws nothing until a review is asked for', () => {
    mountSheet();

    expect(screen.queryByRole('complementary')).toBeNull();
  });

  it('opens as a panel beside the conversation, named by the file under review', async () => {
    mountSheet();

    open(() => useReviewSheet().openProposal('toolu_1'));

    const panel = await sheet();
    expect(panel).not.toHaveAttribute('aria-modal');
    expect(screen.queryByRole('dialog')).toBeNull();
    await waitFor(() => expect(panel).toHaveAccessibleName(/cart\.ts/));
    expect(await screen.findAllByTestId('review-hunk')).toHaveLength(2);
  });

  it('closes on Escape without answering anything', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();

    fireEvent.keyDown(window, { key: 'Escape' });

    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    expect(resolveDiff).not.toHaveBeenCalled();
    expect(deny).not.toHaveBeenCalled();
  });

  it('leaves Escape to the conversation after a click on its plain text', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    const panel = await sheet();
    await waitFor(() => expect(panel.contains(document.activeElement)).toBe(true));

    fireEvent.pointerDown(document.body);
    act(() => (document.activeElement as HTMLElement).blur());
    fireEvent.keyDown(document.body, { key: 'Escape' });

    await act(async () => { await Promise.resolve(); });
    expect(screen.getByRole('complementary')).toBeInTheDocument();
  });

  it('leaves Escape to the conversation while focus is there', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();
    const composer = screen.getByRole('button', { name: 'composer' });
    act(() => composer.focus());

    fireEvent.keyDown(composer, { key: 'Escape' });

    await act(async () => { await Promise.resolve(); });
    expect(screen.getByRole('complementary')).toBeInTheDocument();
  });

  it('stays open when the conversation beside it is clicked', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();

    fireEvent.click(screen.getByRole('button', { name: 'composer' }));

    expect(screen.getByRole('complementary')).toBeInTheDocument();
  });

  it('closes from the close button and from useReviewSheet().close()', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    fireEvent.click(await screen.findByRole('button', { name: 'Close review' }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());

    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();
    open(() => useReviewSheet().close());
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });

  it('leaves the shell usable while open', async () => {
    const { container } = mountSheet();
    const shell = container.querySelector('[data-app-shell]') as HTMLElement;

    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();

    expect(shell).not.toHaveAttribute('inert');
  });

  it('does not take the caret out of a text field when it opens by itself', async () => {
    mountSheet();
    const field = document.createElement('textarea');
    document.body.appendChild(field);
    field.focus();

    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();
    await screen.findAllByTestId('review-hunk');

    expect(document.activeElement).toBe(field);
    field.remove();
  });

  it('takes focus into the panel and puts it back where it was on close', async () => {
    mountSheet();
    const opener = screen.getByRole('button', { name: 'composer' });
    opener.focus();

    open(() => useReviewSheet().openProposal('toolu_1'));
    const dialog = await sheet();
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    fireEvent.keyDown(window, { key: 'Escape' });

    await waitFor(() => expect(document.activeElement).toBe(opener));
  });

  it('does not trap focus: it can leave for the conversation', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await sheet();
    await screen.findAllByTestId('review-hunk');

    const stray = document.createElement('button');
    document.body.appendChild(stray);
    act(() => stray.focus());

    await act(async () => { await Promise.resolve(); });
    expect(document.activeElement).toBe(stray);
    stray.remove();
  });
});

describe('answering a proposal', () => {
  const accepted = (...indices: number[]) => indices.map((i) => blockToAcceptedRange(blocks[i]));

  it('keeps every block on Accept and closes once the answer has gone out', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: /^Accept Ctrl/ }));

    await waitFor(() => expect(resolveDiff).toHaveBeenCalledTimes(1));
    expect(resolveDiff.mock.calls[0][0]).toMatchObject({
      toolUseId: 'toolu_1',
      controlRequestId: 'ctrl-1',
      sessionId: 'sess-1',
      acceptedRanges: accepted(0, 1),
      allowAllEditsThisSession: false,
    });
    expect(resolveDiff.mock.calls[0][0].editedContent).toBeUndefined();
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });

  it('sends only the blocks the reviewer kept', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: 'Reject change 1' }));
    fireEvent.click(screen.getByRole('button', { name: /^Accept Ctrl/ }));

    await waitFor(() => expect(resolveDiff).toHaveBeenCalled());
    expect(resolveDiff.mock.calls[0][0].acceptedRanges).toEqual(accepted(1));
  });

  it('cannot accept once every block is rejected, and can again after undoing one', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: 'Reject change 1' }));
    fireEvent.click(screen.getByRole('button', { name: 'Reject change 2' }));

    const accept = screen.getByRole('button', { name: /^Accept Ctrl/ });
    expect(accept).toBeDisabled();

    fireEvent.click(screen.getByRole('button', { name: 'Undo the answer for change 1' }));
    expect(accept).toBeEnabled();
  });

  it('says how far the reviewer has got', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    expect(await screen.findByText('0 of 2 answered. Accept applies the rest.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Accept change 1' }));
    expect(screen.getByText('1 of 2 answered. Accept applies the rest.')).toBeInTheDocument();
  });

  it('installs the session rule only when asked to', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('checkbox', { name: 'Allow all edits this session' }));
    fireEvent.click(screen.getByRole('button', { name: /^Accept Ctrl/ }));

    await waitFor(() => expect(resolveDiff).toHaveBeenCalled());
    expect(resolveDiff.mock.calls[0][0].allowAllEditsThisSession).toBe(true);
  });

  it('keeps the sheet open and says so when the answer does not get through', async () => {
    resolveDiff.mockRejectedValue(new Error('nope'));
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: /^Accept Ctrl/ }));

    await waitFor(() => expect(toastError).toHaveBeenCalledWith('diffPage.resolveFailed'));
    expect(screen.getByRole('complementary')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Accept Ctrl/ })).toBeEnabled();
  });

  it('stays open with the banner when the approval is held because the file moved', async () => {
    resolveDiff.mockResolvedValue({ outcome: 'held' });
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: /^Accept Ctrl/ }));

    const banner = await screen.findByRole('alert');
    expect(banner).toHaveTextContent('diffPage.baseChanged.held');
    // The question is still open, so the sheet that answers it is too.
    expect(screen.getByRole('complementary')).toBeInTheDocument();
    expect(within(banner).getByRole('button', { name: 'diffPage.baseChanged.refresh' })).toBeEnabled();
    expect(screen.getByRole('button', { name: /^Accept Ctrl/ })).toBeEnabled();
    expect(toastError).not.toHaveBeenCalled();
  });

  it('asks whether the file moved when a review is opened, and says so when it did', async () => {
    refreshDiffPreview.mockResolvedValue({
      outcome: 'unrebuildable',
      reason: 'no-longer-applies',
      preview: null,
    });
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    expect(await screen.findByRole('alert')).toHaveTextContent('diffPage.baseChanged.noLongerApplies');
    expect(refreshDiffPreview).toHaveBeenCalledWith('toolu_1');
  });

  it('answers from the keyboard with the accept shortcut', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await screen.findAllByTestId('review-hunk');

    act(() => dispatchReviewCommand('accept'));

    await waitFor(() => expect(resolveDiff).toHaveBeenCalledTimes(1));
  });

  it('shows the editable renderer on "Edit proposal" and comes back', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: 'Edit proposal' }));
    expect(await screen.findByTestId('edit-surface')).toBeInTheDocument();
    expect(screen.queryAllByTestId('review-hunk')).toHaveLength(0);

    fireEvent.click(screen.getByRole('button', { name: 'Back to review' }));
    expect(await screen.findAllByTestId('review-hunk')).toHaveLength(2);
  });

  it('says there is nothing to review when the request is already answered', async () => {
    getDiffPreview.mockResolvedValue(null);
    mountSheet();

    open(() => useReviewSheet().openProposal('toolu_gone'));

    expect(await screen.findByText('Nothing left to review here')).toBeInTheDocument();
    expect(screen.getByRole('complementary')).toHaveAccessibleName('Nothing left to review here');
  });
});

describe('rejecting with an explanation', () => {
  /** Select a line of a card and write a note on it the keyboard way. */
  async function writeNote(rowText: string, note: string) {
    const row = (await screen.findAllByRole('option')).find((r) => r.textContent?.includes(rowText)) as HTMLElement;
    fireEvent.click(row);
    const listbox = row.closest('[role="listbox"]') as HTMLElement;
    fireEvent.keyDown(listbox, { key: 'Enter' });
    const field = await screen.findByRole('textbox', { name: /Note to the agent/ });
    fireEvent.change(field, { target: { value: note } });
    fireEvent.keyDown(field, { key: 'Enter', ctrlKey: true });
  }

  it('sends the explanation as the reason of the refusal', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: 'Reject and explain' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Tell the agent why' }), { target: { value: 'Use the shorter label.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));

    await waitFor(() => expect(deny).toHaveBeenCalledTimes(1));
    expect(deny).toHaveBeenCalledWith('toolu_1', 'ctrl-1', 'Use the shorter label.', 'sess-1');
    expect(resolveDiff).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });

  it('puts the line notes under the explanation', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await writeNote('line 5 CHANGED', 'Keep this name.');

    expect(await screen.findByTestId('review-note')).toHaveTextContent('Keep this name.');
    fireEvent.click(screen.getByRole('button', { name: 'Reject and explain' }));
    expect(screen.getByText('1 line note is sent with this.')).toBeInTheDocument();
    fireEvent.change(screen.getByRole('textbox', { name: 'Tell the agent why' }), { target: { value: 'Mostly fine.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));

    await waitFor(() => expect(deny).toHaveBeenCalled());
    const reason = deny.mock.calls[0][2] as string;
    expect(reason.startsWith('Mostly fine.')).toBe(true);
    expect(reason).toContain('line 5 of the proposed cart.ts ("line 5 CHANGED"): Keep this name.');
  });

  it('sends the notes alone when no explanation was written', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await writeNote('line 25 CHANGED', 'Not this one.');

    fireEvent.click(await screen.findByRole('button', { name: 'Reject and explain' }));
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));

    await waitFor(() => expect(deny).toHaveBeenCalled());
    expect(deny.mock.calls[0][2]).toMatch(/^Notes on specific lines of the rejected change:/);
  });

  it('is a plain refusal, the one the review always made, when there is nothing to say', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    fireEvent.click(await screen.findByRole('button', { name: 'Reject and explain' }));
    fireEvent.click(screen.getByRole('button', { name: 'Reject' }));

    await waitFor(() => expect(resolveDiff).toHaveBeenCalledTimes(1));
    expect(resolveDiff.mock.calls[0][0].acceptedRanges).toEqual([]);
    expect(deny).not.toHaveBeenCalled();
  });

  it('closes the smallest open thing on Escape: the note, then the explanation, then the sheet', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    const row = (await screen.findAllByRole('option'))[0];
    fireEvent.click(row);
    fireEvent.keyDown(row.closest('[role="listbox"]') as HTMLElement, { key: 'Enter' });
    await screen.findByTestId('review-note-composer');

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('review-note-composer')).toBeNull();
    expect(screen.getByRole('complementary')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Reject and explain' }));
    expect(screen.getByTestId('review-explain')).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('review-explain')).toBeNull();
    expect(screen.getByRole('complementary')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });

  it('opens the explanation from the reject shortcut', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await screen.findAllByTestId('review-hunk');

    act(() => dispatchReviewCommand('reject'));

    expect(await screen.findByTestId('review-explain')).toBeInTheDocument();
  });
});

describe('several proposals waiting', () => {
  beforeEach(() => {
    messages = [assistant('toolu_1', 'Edit', {}), assistant('toolu_2', 'Edit', {})];
    getDiffPreview.mockImplementation(async (id: string) =>
      id === 'toolu_1'
        ? preview('/repo/src/cart.ts')
        : id === 'toolu_2'
          ? preview('/repo/src/prices.ts', { controlRequestId: 'ctrl-2' })
          : null,
    );
  });

  it('steps between them, one file at a time', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    await waitFor(() => expect(position()).toEqual(['1 / 2']));
    expect(screen.getByRole('complementary')).toHaveAccessibleName(/cart\.ts/);

    fireEvent.click(screen.getByRole('button', { name: 'Next file' }));

    expect(position()).toEqual(['2 / 2']);
    await waitFor(() => expect(screen.getByRole('complementary')).toHaveAccessibleName(/prices\.ts/));
    expect(screen.getByRole('button', { name: 'Next file' })).toBeDisabled();

    fireEvent.click(screen.getByRole('button', { name: 'Previous file' }));
    expect(position()).toEqual(['1 / 2']);
  });

  it('steps with the keyboard shortcuts', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await waitFor(() => expect(position()).toEqual(['1 / 2']));

    act(() => dispatchReviewCommand('next-file'));
    expect(position()).toEqual(['2 / 2']);

    act(() => dispatchReviewCommand('previous-file'));
    expect(position()).toEqual(['1 / 2']);
  });

  it('lists the files and says which is next', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));

    const files = await screen.findByRole('navigation', { name: 'Files in this review' });
    expect(within(files).getByRole('button', { name: /cart\.ts/ })).toHaveAttribute('aria-current', 'true');
    expect(within(files).getByRole('button', { name: /prices\.ts.*next/ })).not.toHaveAttribute('aria-current');
  });

  it('moves to the next proposal once one is answered, and closes after the last', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await waitFor(() => expect(position()).toEqual(['1 / 2']));

    fireEvent.click(screen.getByRole('button', { name: /^Accept Ctrl/ }));

    await waitFor(() => expect(screen.getByRole('complementary')).toHaveAccessibleName(/prices\.ts/));
    expect(noStepper()).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: /^Accept Ctrl/ }));
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
    expect(resolveDiff.mock.calls.map((c) => c[0].toolUseId)).toEqual(['toolu_1', 'toolu_2']);
  });

  it('drops a proposal the backend reports answered elsewhere', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    await waitFor(() => expect(position()).toEqual(['1 / 2']));

    act(() => bridgeListeners.get('PERMISSION_RESOLVED')?.({ payload: { controlRequestId: 'ctrl-2' } }));

    await waitFor(() => expect(noStepper()).toBe(true));
  });

  it('keeps the picks of a proposal while another is on screen', async () => {
    mountSheet();
    open(() => useReviewSheet().openProposal('toolu_1'));
    fireEvent.click(await screen.findByRole('button', { name: 'Reject change 1' }));

    fireEvent.click(screen.getByRole('button', { name: 'Next file' }));
    fireEvent.click(screen.getByRole('button', { name: 'Previous file' }));

    expect(screen.getAllByText('Rejected').length).toBeGreaterThan(0);
  });
});


/** Two applied full-file writes: the second's before is the first's after. */
function writeChain(contents: [string, string], secondBefore = contents[0]): LoadedMessageDto[] {
  return [
    assistant('w1', 'Write', { file_path: '/repo/src/doc.ts', content: contents[0] }),
    {
      type: 'user',
      message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'w1', content: 'ok' }] },
      toolUseResult: { type: 'create', originalFile: null, content: contents[0] },
    } as unknown as LoadedMessageDto,
    assistant('w2', 'Write', { file_path: '/repo/src/doc.ts', content: contents[1] }),
    {
      type: 'user',
      message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'w2', content: 'ok' }] },
      toolUseResult: { type: 'update', originalFile: secondBefore, content: contents[1] },
    } as unknown as LoadedMessageDto,
  ];
}

describe('the edits already made', () => {
  const file1 = { path: '/repo/src/cart.ts', added: 1, removed: 1, toolUseIds: ['t_edit'], status: 'applied' as const };
  const file2 = { path: '/repo/README.md', added: 2, removed: 0, toolUseIds: ['t_write'], status: 'applied' as const };

  beforeEach(() => {
    messages = [
      assistant('t_edit', 'Edit', { file_path: '/repo/src/cart.ts', old_string: 'const a = 1;', new_string: 'const a = 2;' }),
      {
        type: 'user',
        message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 't_edit', content: 'ok' }] },
        toolUseResult: {
          structuredPatch: [{ oldStart: 7, oldLines: 1, newStart: 7, newLines: 1, lines: ['-const a = 1;', '+const a = 2;'] }],
        },
      } as unknown as LoadedMessageDto,
      assistant('t_write', 'Write', { file_path: '/repo/README.md', content: '# hi\n\nthere\n' }),
      {
        type: 'user',
        message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 't_write', content: 'ok' }] },
      } as unknown as LoadedMessageDto,
    ];
  });

  it('lists the files and draws the selected one read-only from the CLI record', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1, file2], '/repo/src/cart.ts'));

    expect(await screen.findByTestId('review-session-file')).toBeInTheDocument();
    expect(screen.getByRole('complementary')).toHaveAccessibleName(/cart\.ts/);
    const card = await screen.findByTestId('review-hunk');
    // The record's own numbers: line 7, not a count from the snippet.
    expect(within(card).getAllByRole('option')[1]).toHaveTextContent('7');
    expect(screen.getByText('Applied')).toBeInTheDocument();
    // Read-only: no answer controls anywhere.
    expect(screen.queryByRole('button', { name: /^Accept/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /Reject/ })).toBeNull();
  });

  it('opens on the file it was asked to focus', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1, file2], '/repo/README.md'));

    await waitFor(() => expect(screen.getByRole('complementary')).toHaveAccessibleName(/README\.md/));
  });

  it('says so, and draws no diff, for a Write over a file whose previous version was not recorded', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1, file2], '/repo/README.md'));

    expect(await screen.findByText(/the version it replaced was not recorded, so there is no diff to show/)).toBeInTheDocument();
    expect(screen.queryByTestId('review-hunk')).toBeNull();
    // The text it wrote is there, unmarked.
    expect(document.querySelector('pre')).toHaveTextContent(/# hi\s+there/);
  });

  it('says where line numbers are missing instead of guessing them', async () => {
    messages = [assistant('t_edit', 'Edit', { file_path: '/repo/src/cart.ts', old_string: 'a', new_string: 'b' })];
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file1, status: 'applied' }]));

    expect(await screen.findByText(/was not recorded, so line numbers are left out/)).toBeInTheDocument();
  });

  it('opens beside the chat and lets the same review fill the window and come back', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1]));
    const dialog = await sheet();
    expect(dialog).not.toHaveAttribute('data-expanded');

    fireEvent.click(await screen.findByRole('button', { name: 'Expand review' }));
    expect(dialog).toHaveAttribute('data-expanded', 'true');
    expect(screen.getByRole('button', { name: 'Restore review size' })).toHaveAttribute('aria-pressed', 'true');

    // Escape still belongs to the panel after the size change.
    fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('complementary')).toBeNull());
  });

  it('wraps long lines by default and leaves the choice in the local view', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1]));
    const pane = await screen.findByTestId('review-session-file');
    const scroller = pane.querySelector('[data-wrap]') as HTMLElement;
    expect(scroller).toHaveAttribute('data-wrap', 'on');

    fireEvent.click(screen.getByRole('button', { name: 'Wrap long lines' }));
    expect(scroller).toHaveAttribute('data-wrap', 'off');
    expect(screen.getByRole('button', { name: 'Wrap long lines' })).toHaveAttribute('aria-pressed', 'false');
  });

  it('draws a net change only for a continuous applied full-file chain, with the history behind a toggle', async () => {
    messages = writeChain(['a', 'ab']);
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file2, path: '/repo/src/doc.ts', added: 1, removed: 0, toolUseIds: ['w1', 'w2'] }]));

    expect(await screen.findByTestId('review-net-change')).toBeInTheDocument();
    expect(screen.getByText('Net change')).toBeInTheDocument();
    const history = screen.getByTestId('review-individual-edits') as HTMLDetailsElement;
    expect(history).not.toHaveAttribute('open');
    expect(screen.getAllByTestId('review-session-edit')).toHaveLength(2);
    fireEvent.click(screen.getByText('Individual edits'));
    expect(history).toHaveAttribute('open');

    // A TypeScript file is never offered as a Markdown document.
    expect(screen.queryByRole('button', { name: 'Show final document' })).toBeNull();
  });

  it('offers the Markdown preview for a Markdown file, including a single applied full-text edit', async () => {
    messages = writeChain(['a', 'ab']).slice(0, 2);
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file2, path: '/repo/README.md', toolUseIds: ['w1'] }]));

    expect(await screen.findByTestId('review-net-change')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Show final document' }));
    expect(screen.getByTestId('final-document')).toHaveTextContent('a');
  });

  it('draws one edit once: the net change, with the edit\'s identity on one line', async () => {
    messages = writeChain(['a', 'ab']).slice(0, 2);
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file2, path: '/repo/src/doc.ts', added: 1, removed: 0, toolUseIds: ['w1'] }]));

    // The net change IS the single edit, so neither a per-edit section nor an
    // "Individual edits" heading repeats the same diff under a second title.
    expect(await screen.findByTestId('review-net-change')).toBeInTheDocument();
    expect(screen.queryByText('Individual edits')).toBeNull();
    expect(screen.queryByTestId('review-session-edit')).toBeNull();
    const identity = screen.getByTestId('review-single-edit');
    expect(identity).toHaveTextContent('Write');
    expect(identity).toHaveTextContent('Applied');
  });

  it('opens a file through the host, and offers one way to close the review', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1]));
    await screen.findByTestId('review-session-file');
    fireEvent.click(screen.getByRole('button', { name: 'Open file' }));
    expect(openFile).toHaveBeenCalledWith(file1.path);
    // The X owns closing; a second "Close review" in the footer said it twice.
    expect(screen.getAllByRole('button', { name: 'Close review' })).toHaveLength(1);
  });

  it('refuses the net view when a recorded edit of the file is not loaded', async () => {
    messages = writeChain(['a', 'ab']);
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file2, path: '/repo/src/doc.ts', toolUseIds: ['w1', 'missing', 'w2'] }]));

    expect(await screen.findByText(/recorded edit of this file is not loaded/)).toBeInTheDocument();
    expect(screen.queryByTestId('review-net-change')).toBeNull();
    expect(screen.getAllByTestId('review-session-edit')).toHaveLength(2);
  });

  it('keeps the per-edit view and says why when the chain has a gap', async () => {
    messages = writeChain(['a', 'ab'], 'somewhere else');
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([{ ...file2, path: '/repo/src/doc.ts', toolUseIds: ['w1', 'w2'] }]));

    expect(await screen.findByText(/do not form one continuous before\/after chain/)).toBeInTheDocument();
    expect(screen.queryByTestId('review-net-change')).toBeNull();
    expect(screen.getAllByTestId('review-session-edit')).toHaveLength(2);
  });

  it('steps between files with the file bar', async () => {
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1, file2]));
    await screen.findByTestId('review-session-file');

    fireEvent.click(screen.getByRole('button', { name: 'Next file' }));

    await waitFor(() => expect(screen.getByRole('complementary')).toHaveAccessibleName(/README\.md/));
    expect(position()).toEqual(['2 / 2']);
  });

  it('says the record is not loaded when the conversation does not hold the call', async () => {
    messages = [];
    mountSheet();
    open(() => useReviewSheet().openSessionChanges([file1]));

    expect(await screen.findByText(/not loaded in this conversation yet/)).toBeInTheDocument();
  });

  describe('a pending file', () => {
    const pending = { path: '/repo/src/cart.ts', added: 2, removed: 2, toolUseIds: ['toolu_1'], status: 'pending' as const };

    beforeEach(() => {
      messages = [assistant('toolu_1', 'Edit', { file_path: '/repo/src/cart.ts' })];
    });

    it('jumps to the proposal, which can be answered from there', async () => {
      mountSheet();
      open(() => useReviewSheet().openSessionChanges([pending], pending.path));

      expect(await screen.findByTestId('review-proposal')).toBeInTheDocument();
      fireEvent.click(await screen.findByRole('button', { name: /^Accept Ctrl/ }));

      await waitFor(() => expect(resolveDiff).toHaveBeenCalledTimes(1));
      expect(resolveDiff.mock.calls[0][0].toolUseId).toBe('toolu_1');
    });

    it('falls back to the read-only view when nothing is waiting under that call', async () => {
      getDiffPreview.mockResolvedValue(null);
      mountSheet();
      open(() => useReviewSheet().openSessionChanges([pending], pending.path));

      expect(await screen.findByTestId('review-session-file')).toBeInTheDocument();
      expect(screen.queryByTestId('review-proposal')).toBeNull();
    });
  });
});

describe('the store', () => {
  it('reports open and closed', async () => {
    mountSheet();
    expect(isReviewSheetOpen()).toBe(false);

    open(() => useReviewSheet().openProposal('toolu_1'));
    expect(isReviewSheetOpen()).toBe(true);
    await sheet();
  });

  it('ignores a request with no id', () => {
    mountSheet();

    open(() => useReviewSheet().openProposal(''));

    expect(isReviewSheetOpen()).toBe(false);
  });

  it('hands out the same controls on every render, so they are safe in dependency lists', () => {
    expect(useReviewSheet()).toBe(useReviewSheet());
  });
});
