import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { ApprovalPanel } from '../ApprovalPanel';
import { AskUserQuestionInputPanel } from '../AskUserQuestionInputPanel';
import { Dialog } from '@/components/Dialog';
import { useEscapeLayer } from '@/components/escapeLayer';
import type { PendingAskUserQuestion } from '@/hooks/usePendingAskUserQuestion';
import type { ModelInfo } from '@/types/slashCommand';

/**
 * Who gets Escape while a card that waits on the user is in the stream.
 *
 * The card's Escape denies the request and ends the turn, which is the most
 * destructive thing the key does anywhere in the app, so it must act only when
 * nothing else wants the key (a picker, a list, the drawer, a dialog) and only
 * when it is aimed at the card: focus inside it, nowhere, or in a composer with
 * nothing written in it. These are the cases the validation of the Odak UI found
 * it getting wrong.
 */

const mockDeny = vi.fn();
const mockRespond = vi.fn();
const mockStop = vi.fn();
let mockModels: ModelInfo[] = [];

vi.mock('@/contexts/ApiContext', () => ({
  useApi: () => ({ tools: { deny: mockDeny, respond: mockRespond } }),
}));
// One stream mock for both the question card (stop) and the model picker (model state).
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ stop: mockStop, sessionModel: null, setSessionModel: vi.fn(), appendMessage: vi.fn() }),
}));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({ settings: {}, updateSetting: vi.fn() }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: { syncModelToDefault: true } }),
  useSettingsOrNull: () => null,
}));
vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: { response: { response: { models: mockModels } } } }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: null }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/tmp' }) }));
vi.mock('@/contexts/FableProbeContext', () => ({
  useFableProbe: () => ({ probedAvailable: null, probeFableAvailability: vi.fn() }),
  shouldProbeFable: () => false,
}));
vi.mock('@/hooks/useVersionInfo', () => ({ useVersionInfo: () => ({ cliVersion: '2.1.170' }) }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: vi.fn() }) }));
vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ send: () => ({ then: () => ({ catch: () => undefined }) }) }),
}));

import { ModelSwitchOverlay } from '../ModelSwitchOverlay';

const options = [
  { key: '1', label: 'Yes' },
  { key: '2', label: 'Yes, for this session' },
  { key: '3', label: 'No' },
];

const question: PendingAskUserQuestion['toolUse'] = {
  id: 'tool-ask-1',
  name: 'AskUserQuestion',
  input: {
    questions: [
      {
        question: 'Which database should we use?',
        header: 'Database',
        multiSelect: false,
        options: [
          { label: 'PostgreSQL', description: 'Relational' },
          { label: 'SQLite', description: 'Embedded' },
        ],
      },
    ],
  },
} as PendingAskUserQuestion['toolUse'];

function permissionCard() {
  const props = { onOptionSelect: vi.fn<(index: number) => void>(), onCancel: vi.fn<() => void>() };
  render(<ApprovalPanel title="Run this command?" options={options} {...props} />);
  return props;
}

function questionCard() {
  const onDismiss = vi.fn();
  render(<AskUserQuestionInputPanel toolUse={question} controlRequestId="ctrl-1" onDismiss={onDismiss} />);
  return { onDismiss };
}

const escape = (target: Element | Window = window) => fireEvent.keyDown(target, { key: 'Escape' });

beforeEach(() => {
  mockDeny.mockReset().mockResolvedValue({ status: 'resolved' });
  mockRespond.mockReset().mockResolvedValue(undefined);
  mockStop.mockClear();
  mockModels = [
    { value: 'opus', resolvedModel: 'opus', displayName: 'Opus', description: 'Most capable' },
    { value: 'sonnet', resolvedModel: 'sonnet', displayName: 'Sonnet', description: 'Fast' },
  ];
  Element.prototype.scrollIntoView = vi.fn();
});

afterEach(() => {
  cleanup();
  document.body.innerHTML = '';
});

describe('a card that waits on the user, with nothing else open', () => {
  it('denies the question and stops the turn on Escape, with focus in the card or nowhere', () => {
    const { onDismiss } = questionCard();
    expect(screen.getByText('Which database should we use?')).toBeInTheDocument();

    escape(); // window: focus is on the body
    expect(mockDeny).toHaveBeenCalledWith('tool-ask-1', 'ctrl-1');
    expect(mockStop).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('cancels a permission request on Escape from its own option, and from nowhere', () => {
    const props = permissionCard();

    escape(screen.getByRole('button', { name: /1\s*Yes$/ }));
    expect(props.onCancel).toHaveBeenCalledTimes(1);

    escape(document.body);
    expect(props.onCancel).toHaveBeenCalledTimes(2);
  });

  it('cancels a question from the box that holds "Other"', () => {
    const { onDismiss } = questionCard();
    fireEvent.click(screen.getByText('Other'));
    const other = document.querySelector('textarea') as HTMLTextAreaElement;
    act(() => other.focus());

    escape(other);
    expect(mockDeny).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });
});

/** The chat composer as the page marks it (ChatInput's wrapper carries data-composer), with a draft in it. */
function withComposer() {
  const wrap = document.createElement('div');
  wrap.setAttribute('data-composer', '');
  const composer = document.createElement('textarea');
  composer.setAttribute('aria-label', 'composer');
  composer.value = 'a draft the card must not eat';
  wrap.appendChild(composer);
  document.body.appendChild(wrap);
  composer.focus();
  return composer;
}

describe('typing in the composer while a card is open', () => {
  it('leaves Escape in the composer alone: the question is not denied and the turn not stopped', () => {
    const composer = withComposer();
    const { onDismiss } = questionCard();
    // The card does not take focus from a draft in progress.
    expect(document.activeElement).toBe(composer);

    escape(composer);
    expect(mockDeny).not.toHaveBeenCalled();
    expect(mockStop).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();
  });

  it('does the same for a permission request, and its digit keys do not answer it', () => {
    const composer = withComposer();
    const props = permissionCard();
    expect(document.activeElement).toBe(composer);

    escape(composer);
    fireEvent.keyDown(composer, { key: '1' });
    expect(props.onCancel).not.toHaveBeenCalled();
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });

  it('still takes focus when the composer is empty, as before', () => {
    const composer = withComposer();
    composer.value = '';
    questionCard();
    expect(document.activeElement).not.toBe(composer);
  });
});

describe('an empty composer has focus while a card is open', () => {
  it('denies the question and stops the turn on Escape, as it would from inside the card', () => {
    const composer = withComposer();
    composer.value = '';
    const { onDismiss } = questionCard();
    act(() => composer.focus()); // the card took focus on mount; put it back
    expect(document.activeElement).toBe(composer);

    escape(composer);
    expect(mockDeny).toHaveBeenCalledWith('tool-ask-1', 'ctrl-1');
    expect(mockStop).toHaveBeenCalledTimes(1);
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('cancels a permission request', () => {
    const composer = withComposer();
    composer.value = '';
    const props = permissionCard();
    act(() => composer.focus());

    escape(composer);
    expect(props.onCancel).toHaveBeenCalledTimes(1);
  });

  it('counts a composer holding only blanks as empty, and one with a draft as not', () => {
    const composer = withComposer();
    composer.value = '  \n ';
    const props = permissionCard();
    act(() => composer.focus());

    escape(composer);
    expect(props.onCancel).toHaveBeenCalledTimes(1);

    composer.value = 'x';
    escape(composer);
    expect(props.onCancel).toHaveBeenCalledTimes(1);
  });

  it('works for the composer editor, an editable div whose text is its content', () => {
    const wrap = document.createElement('div');
    wrap.setAttribute('data-composer', '');
    const editor = document.createElement('div');
    editor.setAttribute('role', 'textbox');
    editor.setAttribute('contenteditable', 'plaintext-only');
    editor.tabIndex = 0;
    wrap.appendChild(editor);
    document.body.appendChild(wrap);
    const props = permissionCard();
    act(() => editor.focus());

    escape(editor);
    expect(props.onCancel).toHaveBeenCalledTimes(1);

    editor.textContent = 'half a sentence';
    escape(editor);
    expect(props.onCancel).toHaveBeenCalledTimes(1);
  });

  it('is only the composer: any other empty field keeps its Escape', () => {
    const search = document.createElement('input');
    document.body.appendChild(search);
    const props = permissionCard();
    act(() => search.focus());

    escape(search);
    expect(props.onCancel).not.toHaveBeenCalled();
  });

  it('still lets an open layer take the key first', () => {
    const composer = withComposer();
    composer.value = '';
    const props = permissionCard();
    const onClose = vi.fn();
    render(<ModelSwitchOverlay placement="composer" onClose={onClose} />);
    act(() => composer.focus());

    escape(composer);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(props.onCancel).not.toHaveBeenCalled();
  });
});

describe('another layer is open over the card', () => {
  it('leaves an Escape that is still held from the layer it closed', () => {
    const { onCancel } = permissionCard();
    fireEvent.keyDown(window, { key: 'Escape', repeat: true });
    expect(onCancel).not.toHaveBeenCalled();
    escape();
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('lets the model picker take Escape: it closes, the card is left waiting', () => {
    const props = permissionCard();
    const onClose = vi.fn();
    const { unmount } = render(<ModelSwitchOverlay placement="composer" onClose={onClose} />);
    expect(screen.getByText('Select a model')).toBeInTheDocument();

    // Focus is in the card, which is where the key would otherwise have been its.
    escape(screen.getByRole('button', { name: /1\s*Yes$/ }));
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(props.onCancel).not.toHaveBeenCalled();

    // The picker is gone; the next Escape is the card's.
    unmount();
    escape(screen.getByRole('button', { name: /1\s*Yes$/ }));
    expect(props.onCancel).toHaveBeenCalledTimes(1);
  });

  it('lets the model picker take Escape over a question, even though the question registered first', () => {
    const { onDismiss } = questionCard();
    const onClose = vi.fn();
    render(<ModelSwitchOverlay placement="composer" onClose={onClose} />);

    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(mockDeny).not.toHaveBeenCalled();
    expect(mockStop).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();
  });

  it('lets a list that closes on Escape itself (mention, slash commands, a menu) keep it', () => {
    function List() {
      const [open, setOpen] = useState(true);
      useEscapeLayer(open);
      return open ? (
        <ul
          tabIndex={0}
          aria-label="mentions"
          onKeyDown={(e) => { if (e.key === 'Escape') { e.preventDefault(); setOpen(false); } }}
        >
          <li>src/</li>
        </ul>
      ) : null;
    }
    const { onDismiss } = questionCard();
    render(<List />);
    const list = screen.getByRole('list', { name: 'mentions' });
    act(() => list.focus());

    escape(list);
    expect(screen.queryByRole('list', { name: 'mentions' })).not.toBeInTheDocument();
    expect(mockDeny).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();

    // And with the list gone, Escape is the card's again.
    escape();
    expect(mockDeny).toHaveBeenCalledTimes(1);
  });

  it('lets a dialog take Escape over a question', () => {
    const onClose = vi.fn();
    const { onDismiss } = questionCard();
    render(<Dialog label="Rename" onClose={onClose}><button type="button">OK</button></Dialog>);

    escape();
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(mockDeny).not.toHaveBeenCalled();
    expect(onDismiss).not.toHaveBeenCalled();
  });

  it('keeps digit keys from answering a permission request while a layer is open', () => {
    const props = permissionCard();
    render(<Dialog label="Rename" onClose={vi.fn()}><button type="button">OK</button></Dialog>);

    fireEvent.keyDown(document.body, { key: '1' });
    expect(props.onOptionSelect).not.toHaveBeenCalled();
  });
});
