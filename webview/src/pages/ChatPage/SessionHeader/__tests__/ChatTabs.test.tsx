import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { RunningSession } from '@/components/AppShell/useRunningSessions';

const stored = { sessions: [] as { id: string; title: string; updatedAt: Date }[] };
let push: ((message: unknown) => void) | null = null;
vi.mock('@/contexts/SessionContext', async () => {
  const { useLocation: at } = await import('react-router-dom');
  return {
    useSessionContext: () => {
      const id = at().pathname.split('/')[2];
      return { sessions: stored.sessions, currentSessionId: id === 'new' ? null : id };
    },
  };
});
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: 'D:/app' }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false }) }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContextOrNull: () => ({
    subscribe: (_type: string, listener: (message: unknown) => void) => { push = listener; return () => {}; },
  }),
}));
const isUnread = vi.fn(() => false);
vi.mock('@/components/AppShell/useSessionMarks', () => ({ useSessionMarks: () => ({ isUnread }) }));

import { AppShellContext, type AppShellValue } from '@/components/AppShell/AppShellContext';
import { NEW_CHAT_EVENT } from '@/components/AppShell/railState';
import { resetOpenChats, showChat } from '@/components/AppShell/openChats';
import { ChatTabs, fittingTabs } from '../ChatTabs';

const chat = (id: string, dir = 'D:/app') => ({
  id, title: `Chat ${id}`, workingDir: dir, href: `/sessions/${id}?workingDir=${encodeURIComponent(dir)}`,
});

const shell = {
  projects: { projects: [{ name: 'app', path: 'D:/app' }], projectMeta: [{ path: 'D:/app', name: 'My app' }] },
} as unknown as AppShellValue;

function Address() {
  return <output>{useLocation().pathname}</output>;
}
function show(path: string, running: ReadonlyMap<string, RunningSession> = new Map()) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <AppShellContext.Provider value={shell}>
        <ChatTabs title="" running={running}><h1>Narrow title</h1></ChatTabs>
      </AppShellContext.Provider>
      <Address />
    </MemoryRouter>,
  );
}
const address = () => screen.getByRole('status', { hidden: true }).textContent;
const tabs = () => screen.getAllByRole('tab').map((tab) => tab.textContent);

beforeEach(() => {
  localStorage.clear();
  resetOpenChats();
  stored.sessions = [];
  isUnread.mockReturnValue(false);
});

describe('ChatTabs', () => {
  it('is there with one chat open too, with the project in the tooltip and on its tile', () => {
    showChat(chat('a'));
    show('/sessions/a?workingDir=D%3A%2Fapp');
    expect(tabs()).toEqual(['Chat a']);
    expect(screen.getByRole('tab')).toHaveAttribute('title', 'Chat a\nMy app');
    expect(screen.getByRole('tab').querySelector('[data-initials]')).toHaveAttribute('data-initials', 'MA');
    expect(screen.queryByText('Narrow title')).not.toBeInTheDocument();
  });

  it('opens a new chat when the last tab is closed, and has nothing to close on a new chat alone', () => {
    showChat(chat('a'));
    const asked = vi.fn();
    window.addEventListener(NEW_CHAT_EVENT, asked);
    const { unmount } = show('/sessions/a?workingDir=D%3A%2Fapp');
    fireEvent.click(screen.getByRole('button', { name: 'Close the tab Chat a' }));
    expect(asked).toHaveBeenCalledOnce();
    unmount();
    resetOpenChats();
    show('/sessions/new?workingDir=D%3A%2Fapp');
    expect(tabs()).toEqual(['New chat']);
    expect(screen.queryByRole('button', { name: /Close the tab/ })).not.toBeInTheDocument();
    window.removeEventListener(NEW_CHAT_EVENT, asked);
  });

  it('answers to the keys of a browser: next, previous and close', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    show('/sessions/c?workingDir=D%3A%2Fapp');
    fireEvent.keyDown(document.body, { key: 'Tab', ctrlKey: true });
    expect(address()).toBe('/sessions/a');
    fireEvent.keyDown(document.body, { key: 'Tab', ctrlKey: true, shiftKey: true });
    expect(address()).toBe('/sessions/c');
    fireEvent.keyDown(document.body, { key: 'w', ctrlKey: true });
    expect(address()).toBe('/sessions/b');
    expect(tabs()).toEqual(['Chat a', 'Chat b']);
  });

  it('carries a tab to where the pointer takes it, and a small move is still a click', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    show('/sessions/a?workingDir=D%3A%2Fapp');
    const places = () => [...document.querySelectorAll<HTMLElement>('[data-chat-tab]')];
    // Laid out by its place in the row, 100px each.
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function rect(this: Element) {
      const at = places().indexOf(this as HTMLElement);
      return { left: at * 100, right: at * 100 + 100 } as DOMRect;
    });
    const tab = places()[0];
    fireEvent.pointerDown(tab, { button: 0, clientX: 50 });
    fireEvent.pointerMove(tab, { clientX: 53 });
    expect(tab).not.toHaveAttribute('data-carried');
    fireEvent.pointerMove(tab, { clientX: 250 });
    expect(tabs()).toEqual(['Chat b', 'Chat c', 'Chat a']);
    fireEvent.pointerUp(places()[2], { clientX: 250 });
    expect(document.querySelector('[data-carried]')).toBeNull();
    vi.restoreAllMocks();
  });

  it('shows the open chats, of other projects too, and moves the window to the one clicked', () => {
    showChat(chat('a'));
    showChat(chat('b', 'D:/other'));
    show('/sessions/a?workingDir=D%3A%2Fapp');
    expect(tabs()).toEqual(['Chat a', 'Chat b']);
    expect(screen.getByRole('tab', { selected: true })).toHaveTextContent('Chat a');
    fireEvent.click(screen.getByRole('tab', { name: 'Chat b' }));
    expect(address()).toBe('/sessions/b');
    expect(screen.getByRole('tab', { selected: true })).toHaveTextContent('Chat b');
  });

  it('has a tab for a chat that has not started, which goes when another is opened', () => {
    showChat(chat('a'));
    show('/sessions/new?workingDir=D%3A%2Fapp');
    expect(tabs()).toEqual(['Chat a', 'New chat']);
    fireEvent.click(screen.getByRole('tab', { name: 'Chat a' }));
    expect(tabs()).toEqual(['Chat a']);
  });

  it('closes a tab with its button, the middle mouse button and Delete, and goes to its neighbour', () => {
    ['a', 'b', 'c', 'd'].forEach((id) => showChat(chat(id)));
    show('/sessions/b?workingDir=D%3A%2Fapp');
    fireEvent.click(screen.getByRole('button', { name: 'Close the tab Chat b' }));
    expect(address()).toBe('/sessions/c');
    expect(tabs()).toEqual(['Chat a', 'Chat c', 'Chat d']);
    fireEvent(screen.getByRole('tab', { name: 'Chat a' }), new MouseEvent('auxclick', { bubbles: true, button: 1 }));
    expect(tabs()).toEqual(['Chat c', 'Chat d']);
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Chat c' }), { key: 'Delete' });
    expect(address()).toBe('/sessions/d');
    expect(tabs()).toEqual(['Chat d']);
  });

  it('closes the others from the menu of a tab', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    show('/sessions/a?workingDir=D%3A%2Fapp');
    fireEvent.contextMenu(screen.getByRole('tab', { name: 'Chat b' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: 'Close other tabs' }));
    expect(address()).toBe('/sessions/b');
    expect(tabs()).toEqual(['Chat b']);
  });

  it('marks what each chat does: waiting, running and unread', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    stored.sessions = [{ id: 'b', title: 'Chat b', updatedAt: new Date() }];
    isUnread.mockReturnValue(true);
    show('/sessions/a?workingDir=D%3A%2Fapp', new Map([['c', { status: 'waiting', workingDir: 'D:/app', createdAt: 1 }]]));
    const mark = (name: RegExp) => screen.getByRole('tab', { name });
    expect(mark(/Chat c/).querySelector('[data-rail-status="waiting"]')).not.toBeNull();
    expect(mark(/Chat b/).querySelector('[data-tab-unread]')).not.toBeNull();
    expect(mark(/Chat a/).querySelector('[data-tab-unread],[data-rail-status]')).toBeNull();
  });

  it('follows a new title and drops a deleted chat', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    show('/sessions/a?workingDir=D%3A%2Fapp');
    act(() => push?.({ payload: { action: 'rename', session: { sessionId: 'b', title: 'Better' } } }));
    act(() => push?.({ payload: { action: 'delete', session: { sessionId: 'c' } } }));
    expect(tabs()).toEqual(['Chat a', 'Better']);
  });

  it('keeps the chat on screen among the tabs that fit', () => {
    const all = ['a', 'b', 'c', 'd'].map((id) => ({ id }));
    expect(fittingTabs(all, 4, 'd')).toBe(all);
    expect(fittingTabs(all, 2, 'a').map(({ id }) => id)).toEqual(['a', 'b']);
    expect(fittingTabs(all, 2, 'd').map(({ id }) => id)).toEqual(['a', 'd']);
  });
});
