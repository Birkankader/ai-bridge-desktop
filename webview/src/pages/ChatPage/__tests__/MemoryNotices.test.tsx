import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import { MessageType, type EngineEvent, type EngineEventEnvelope } from '@/shared';
import { Route } from '@/router/routes';
import { getTextContent } from '@/types';
import { OPEN_SETTINGS_EVENT, type OpenSettingsDetail } from '@/utils/openSettingsAt';
import { SystemMessageRenderer } from '../message-renderers/SystemMessageRenderer';
import { forgetRecallMarks } from '../message-renderers/MemoryRecallNotice';

const send = vi.hoisted(() => vi.fn());
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'chat', workingDirectory: '/project' }),
}));

const J = 'a'.repeat(32);
const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'chat', runId: 'run', seq,
  timestamp: '2026-11-12T00:00:00.000Z', event,
});
const saved = (source: 'chat' | 'harness' | 'curate'): EngineEvent => ({
  type: 'memory_saved', source,
  entries: [
    { folder: J, folderName: 'acme-j', key: 'tests', type: 'rule', summary: 'Run tests through build.sh.', updatedAt: '2026-11-12T10:00:00.000Z' },
    { folder: J, folderName: 'acme-j', key: 'note-cargo-test-1a2b3c4d', type: 'lesson', summary: '`cargo test` failed; build.sh worked instead.', updatedAt: '2026-11-12T10:00:01.000Z' },
  ],
});
const draw = (event: EngineEvent) => {
  const row = projectNativeEvent([], frame(7, event)).find(message => message.nativeMemorySaved);
  return render(<SystemMessageRenderer message={row!} />);
};
const entry = (key: string) => document.querySelector(`[data-memory-saved-entry="${key}"]`) as HTMLElement;

// A block, not an expression: a function returned from the hook would be called as its cleanup.
beforeEach(() => {
  send.mockReset();
  forgetRecallMarks();
});
afterEach(cleanup);

describe('what went into a project\'s memory without a card', () => {
  it('lists each entry with its kind, project and text, and says the agent saved it', () => {
    draw(saved('chat'));
    expect(document.querySelector('[data-memory-saved]')).toHaveTextContent('Saved to this project\'s memory:');
    expect(within(entry('tests')).getByText('Run tests through build.sh.')).toBeInTheDocument();
    expect(entry('tests')).toHaveTextContent('Rule');
    expect(entry('tests')).toHaveTextContent('acme-j');
    expect(entry('note-cargo-test-1a2b3c4d')).toHaveTextContent('Note');
  });

  it('says so when the app learned it from a command that failed and was fixed', () => {
    draw(saved('harness'));
    expect(document.querySelector('[data-memory-saved]')).toHaveTextContent(
      'A command failed and was then fixed, so the app saved what fixed it to this project\'s memory:');
  });

  it('says so when the app curated it from what a turn taught', () => {
    draw(saved('curate'));
    expect(document.querySelector('[data-memory-saved]')).toHaveTextContent(
      "The app saved what this turn taught to this project's memory:");
  });

  it('takes one save back with Undo and shows it as undone', async () => {
    send.mockResolvedValue({});
    draw(saved('harness'));
    fireEvent.click(screen.getByRole('button', { name: 'Undo: tests' }));
    expect(send).toHaveBeenCalledWith(MessageType.UNDO_NATIVE_MEMORY_ENTRY,
      { folder: J, key: 'tests', updatedAt: '2026-11-12T10:00:00.000Z' });
    await waitFor(() => expect(within(entry('tests')).getByText('Undone')).toBeInTheDocument());
    expect(screen.queryByRole('button', { name: 'Undo: tests' })).toBeNull();
    // The other entry is still in memory and can still be taken back.
    expect(screen.getByRole('button', { name: 'Undo: note-cargo-test-1a2b3c4d' })).toBeEnabled();
  });

  it('shows the core\'s reason when the entry changed since, and keeps Undo', async () => {
    send.mockRejectedValue(new Error('This entry changed since it was saved, so it was left as it is.'));
    draw(saved('chat'));
    fireEvent.click(screen.getByRole('button', { name: 'Undo: tests' }));
    expect(await within(entry('tests')).findByRole('alert')).toHaveTextContent('changed since it was saved');
    expect(screen.getByRole('button', { name: 'Undo: tests' })).toBeEnabled();
    expect(within(entry('tests')).queryByText('Undone')).toBeNull();
  });

  it('names a note that was left for the user to approve, with the way to its answer and nothing to undo', () => {
    draw({ type: 'memory_saved', source: 'curate', entries: [], waiting: [
      { folder: J, folderName: 'acme-j', key: 'note-generated', type: 'lesson', summary: 'Never delete the generated folder.' },
    ] });
    const notice = document.querySelector('[data-memory-saved]') as HTMLElement;
    expect(notice).toHaveTextContent('it was left for you to approve:');
    expect(notice).not.toHaveTextContent("The app saved what this turn taught to this project's memory:");
    expect(entry('note-generated')).toHaveTextContent('Never delete the generated folder.');
    expect(screen.queryByRole('button', { name: /Undo/ })).toBeNull();

    const opened: OpenSettingsDetail[] = [];
    const listen = (event: Event) => { opened.push((event as CustomEvent<OpenSettingsDetail>).detail); };
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    fireEvent.click(screen.getByRole('button', { name: 'Answer in Settings › Memory' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
    expect(opened).toEqual([{ route: Route.SETTINGS_MEMORY, settingId: 'memory' }]);
  });

  it('draws nothing for a record with no entries', () => {
    const messages = projectNativeEvent([], frame(7, { type: 'memory_saved', source: 'harness', entries: [] }));
    expect(messages.some(message => message.nativeMemorySaved)).toBe(false);
  });
});

describe('what the app reminded the model of', () => {
  const recall = (keys: string[]): EngineEvent => ({
    type: 'memory_recall', reasons: ['command'],
    entries: keys.map(key => ({ id: `p:${J}:${key}`, folder: J, key, type: 'lesson', summary: 'A note.', hash: 'h', date: '2026-11-10', match: 'command' })),
  });

  it('is one quiet line with how many notes and their names', () => {
    const messages = projectNativeEvent([], frame(9, recall(['note-link', 'note-cargo'])));
    const row = messages.find(message => message.uuid === 'native-memory-recall:9');
    expect(row && getTextContent(row)).toBe('Reminded from memory (2): note-link, note-cargo');
    render(<SystemMessageRenderer message={row!} />);
    expect(screen.getByRole('status')).toHaveTextContent('Reminded from memory (2): note-link, note-cargo');
  });

  it('adds no row when nothing was delivered', () => {
    expect(projectNativeEvent([], frame(9, recall([]))).some(message => message.uuid === 'native-memory-recall:9')).toBe(false);
  });

  const drawRecall = () => {
    const row = projectNativeEvent([], frame(9, recall(['note-link', 'note-cargo'])))
      .find(message => message.uuid === 'native-memory-recall:9');
    render(<SystemMessageRenderer message={row!} />);
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
  };
  const recalled = (key: string) => document.querySelector(`[data-memory-recall-entry="${key}"]`) as HTMLElement;

  it('marks one note not helpful with the hash the chat was shown, and takes the mark back with Undo', async () => {
    send.mockResolvedValue({});
    drawRecall();
    expect(screen.getByRole('button', { name: 'Details' })).toHaveAttribute('aria-expanded', 'true');
    expect(recalled('note-link')).toHaveTextContent('A note.');
    fireEvent.click(screen.getByRole('button', { name: 'Not helpful: note-link' }));
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL,
      { folder: J, key: 'note-link', hash: 'h', helpful: false });
    await waitFor(() => expect(within(recalled('note-link')).getByText('Marked not helpful')).toBeInTheDocument());
    // Drawn again (the chat reopened), the line still shows the mark.
    cleanup();
    drawRecall();
    expect(within(recalled('note-link')).getByText('Marked not helpful')).toBeInTheDocument();
    // The other note is untouched.
    expect(screen.getByRole('button', { name: 'Not helpful: note-cargo' })).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Undo: note-link' }));
    expect(send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL,
      { folder: J, key: 'note-link', hash: 'h', helpful: true });
    expect(await screen.findByRole('button', { name: 'Not helpful: note-link' })).toBeEnabled();
  });

  it("shows the core's reason when the note changed since, and keeps the button", async () => {
    send.mockRejectedValue(new Error('This entry changed since the chat showed it, so it was left as it is.'));
    drawRecall();
    fireEvent.click(screen.getByRole('button', { name: 'Not helpful: note-cargo' }));
    expect(await within(recalled('note-cargo')).findByRole('alert')).toHaveTextContent('changed since the chat showed it');
    expect(screen.getByRole('button', { name: 'Not helpful: note-cargo' })).toBeEnabled();
  });
});
