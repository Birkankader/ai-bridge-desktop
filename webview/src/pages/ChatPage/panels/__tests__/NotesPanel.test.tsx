import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  handlers: new Map<string, (message: { payload?: unknown }) => void>(),
}));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    send: bridge.send,
    subscribe: (type: string, handler: (message: { payload?: unknown }) => void) => {
      bridge.handlers.set(type, handler);
      return () => bridge.handlers.delete(type);
    },
  }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContextOrNull: () => ({ currentSessionId: 's1', sessions: [{ id: 's1', title: 'Fix the cache' }] }),
}));
vi.mock('../../performance/MessageMarkdown', () => ({
  MessageMarkdown: ({ content }: { content: string }) => <div>{content}</div>,
}));

import { NotesPanel } from '../NotesPanel';
import { NotesKeeper } from '../NotesKeeper';
import { addToNotes, noteForComposer, samePath } from '../notesStore';
import { setPanelOpen } from '../panelState';
import { INSERT_INTO_COMPOSER_EVENT } from '../../ChatInput/composerEvents';

let stored: Array<{ id: string; text: string; createdAt: string; updatedAt: string; source?: unknown }>;

beforeEach(() => {
  stored = [
    { id: 'n1', text: 'older note', createdAt: '2026-12-01T10:00:00Z', updatedAt: '2026-12-01T10:00:00Z', source: { kind: 'user' } },
    { id: 'n2', text: 'newer note about builds', createdAt: '2026-12-02T10:00:00Z', updatedAt: '2026-12-02T10:00:00Z', source: { kind: 'agent', sessionId: 's1' } },
  ];
  bridge.send.mockReset();
  bridge.handlers.clear();
  bridge.send.mockImplementation(async (type: string, payload: { id?: string; text?: string; source?: unknown }) => {
    if (type === MessageType.GET_NOTES) return { notes: stored };
    if (type === MessageType.SAVE_NOTE) {
      const note = { id: payload.id ?? `n${stored.length + 1}`, text: payload.text ?? '', createdAt: 'x', updatedAt: 'x', source: payload.source };
      stored = payload.id ? stored.map((old) => (old.id === payload.id ? note : old)) : [...stored, note];
      return { note };
    }
    if (type === MessageType.DELETE_NOTE) {
      stored = stored.filter((note) => note.id !== payload.id);
      return {};
    }
    throw new Error(`unexpected ${type}`);
  });
});

afterEach(() => {
  setPanelOpen('notes', false);
});

describe('the Notes tab', () => {
  it('lists the folder notes newest first, filters them and adds one written here', async () => {
    setPanelOpen('notes', true);
    render(<NotesPanel />);
    const items = await screen.findAllByRole('listitem');
    expect(items[0].textContent).toContain('newer note about builds');
    expect(items[1].textContent).toContain('older note');
    expect(items[0].textContent).toContain('The agent');

    fireEvent.change(screen.getByRole('searchbox', { name: 'Search notes' }), { target: { value: 'BUILDS' } });
    expect(screen.getAllByRole('listitem')).toHaveLength(1);

    fireEvent.change(screen.getByRole('searchbox', { name: 'Search notes' }), { target: { value: 'büılds' } });
    expect(screen.getAllByRole('listitem')).toHaveLength(1);

    fireEvent.change(screen.getByRole('textbox', { name: 'New note' }), { target: { value: 'a new one' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SAVE_NOTE, { workingDir: '/repo', text: 'a new one', source: { kind: 'user' } }));
  });

  it('puts a note into the composer as a quote and reloads when any window changes the folder', async () => {
    setPanelOpen('notes', true);
    render(<NotesPanel />);
    await screen.findAllByRole('listitem');
    const inserted: string[] = [];
    const listener = (event: Event) => inserted.push((event as CustomEvent<{ text: string }>).detail.text);
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    fireEvent.click(screen.getAllByRole('button', { name: 'Add to chat' })[0]);
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, listener);
    expect(inserted).toEqual(['> newer note about builds\n\n']);

    stored = [...stored, { id: 'n3', text: 'from another window', createdAt: 'y', updatedAt: 'y' }];
    act(() => bridge.handlers.get(MessageType.NOTES_CHANGED)?.({ payload: { workingDir: 'C:/other' } }));
    expect(screen.queryByText('from another window')).toBeNull();
    act(() => bridge.handlers.get(MessageType.NOTES_CHANGED)?.({ payload: { workingDir: '/repo/' } }));
    expect(await screen.findByText('from another window')).toBeTruthy();
  });

  it('edits and deletes a note', async () => {
    setPanelOpen('notes', true);
    render(<NotesPanel />);
    await screen.findAllByRole('listitem');
    fireEvent.click(screen.getAllByRole('button', { name: 'Edit' })[1]);
    fireEvent.change(screen.getByRole('textbox', { name: 'Note text' }), { target: { value: 'changed' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SAVE_NOTE, { workingDir: '/repo', id: 'n1', text: 'changed' }));
    fireEvent.click(screen.getAllByRole('button', { name: 'Delete' })[0]);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NOTE, { workingDir: '/repo', id: 'n2' }));
  });

  it('keeps text sent with Add to notes in the folder, with the chat it came from', async () => {
    render(<NotesKeeper />);
    act(() => addToNotes({ text: '  selected words  ' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SAVE_NOTE, {
      workingDir: '/repo',
      text: 'selected words',
      source: { kind: 'chat', sessionId: 's1', title: 'Fix the cache' },
    }));
  });
});

describe('note helpers', () => {
  it('quotes every line and compares folder spellings', () => {
    expect(noteForComposer({ text: 'one\n\ntwo\n' })).toBe('> one\n>\n> two\n\n');
    expect(samePath('C:\\Repo\\', 'c:/repo')).toBe(true);
    expect(samePath('/a', '/b')).toBe(false);
  });
});
