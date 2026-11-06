import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { SessionMetaDto } from '@/dto';
import { MessageType, type ChildSessionRow } from '@/shared';
import { i18n } from '@/i18n';
import { RailChatList } from '../RailChatList';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(() => () => {}), isConnected: true }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContextOrNull: () => bridge }));

function chat(id: string, title: string, childCount?: number): SessionMetaDto {
  return Object.assign(new SessionMetaDto(), {
    id, title, updatedAt: new Date(), createdAt: new Date(), sessionDir: '/project', ...(childCount ? { childCount } : {}),
  });
}

const rows: ChildSessionRow[] = [
  { id: 'dev', kind: 'native', parentSessionId: 'root', title: 'Develop', status: 'completed' },
  { id: 'test', kind: 'native', parentSessionId: 'root', title: 'Test', status: 'running' },
  { id: 'check', kind: 'native', parentSessionId: 'root', title: 'Validate', status: 'failed' },
];

function renderList(overrides: Partial<Parameters<typeof RailChatList>[0]> = {}, onOpen = vi.fn()) {
  render(
    <RailChatList
      sessions={[chat('root', 'Root chat', 3)]}
      limit={8}
      onLimitChange={vi.fn()}
      hasMore={false}
      onLoadMore={vi.fn()}
      currentSessionId="root"
      tabStopId="root"
      statusOf={(id) => (id === 'test' ? 'running' : null)}
      onFocusRow={vi.fn()}
      onSelect={vi.fn()}
      onOpenInNewWindow={vi.fn()}
      onRename={vi.fn()}
      onDelete={vi.fn()}
      empty={null}
      children={{ workingDirOf: () => '/project', parentOfOpenChat: null, onOpen }}
      {...overrides}
    />,
  );
  return onOpen;
}

beforeEach(() => {
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => (
    type === MessageType.GET_CHILD_SESSIONS ? { sessions: rows } : {}
  ));
});

describe('child chats in the rail', () => {
  it('nests the open chat\'s children under it, each saying only what is worth saying', async () => {
    renderList();
    const develop = await screen.findByRole('button', { name: /Develop/ });
    expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_CHILD_SESSIONS, { workingDir: '/project', sessionId: 'root' });
    expect(develop.closest('[data-rail-children]')).not.toBeNull();
    expect(develop.textContent).toBe('Develop');
    expect(screen.getByRole('button', { name: /^Test/ }).textContent).toContain(i18n.t('rail.running', { ns: 'shell' }));
    expect(screen.getByRole('button', { name: /Validate/ }).textContent).toContain(i18n.t('rail.childStatus.failed', { ns: 'shell' }));
  });

  it('opens a child through the list, with the folder of its parent', async () => {
    const onOpen = renderList();
    fireEvent.click(await screen.findByRole('button', { name: /Develop/ }));
    expect(onOpen).toHaveBeenCalledWith(rows[0], '/project');
  });

  it('lets the chevron close and open them, and a closed chat asks for nothing', async () => {
    renderList({ currentSessionId: null });
    expect(screen.queryByRole('button', { name: /Develop/ })).toBeNull();
    expect(bridge.send).not.toHaveBeenCalled();
    const toggle = screen.getByRole('button', { name: i18n.t('rail.showChildChats', { ns: 'shell', title: 'Root chat' }) });
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(toggle);
    await screen.findByRole('button', { name: /Develop/ });
    fireEvent.click(screen.getByRole('button', { name: i18n.t('rail.hideChildChats', { ns: 'shell', title: 'Root chat' }) }));
    await waitFor(() => expect(screen.queryByRole('button', { name: /Develop/ })).toBeNull());
  });

  it('has no chevron on a chat that started nothing', async () => {
    bridge.send.mockImplementation(async () => ({ sessions: [] }));
    renderList({ sessions: [chat('root', 'Root chat')] });
    await waitFor(() => expect(bridge.send).toHaveBeenCalled());
    expect(document.querySelector('[data-rail-child-toggle]')).toBeNull();
  });

  it('keeps the parent of an open child on the list, past the shown limit, and opens it', async () => {
    renderList({
      sessions: [chat('newer', 'Newer chat'), chat('root', 'Root chat', 3)],
      limit: 1,
      currentSessionId: 'dev',
      children: { workingDirOf: () => '/project', parentOfOpenChat: 'root', onOpen: vi.fn() },
    });
    expect(document.querySelector('[data-rail-session="root"]')).not.toBeNull();
    const develop = await screen.findByRole('button', { name: /Develop/ });
    expect(develop.getAttribute('aria-current')).toBe('page');
  });

  it('draws the mark of the user\'s agent that runs a child, and none for the general agent', async () => {
    bridge.send.mockImplementation(async (type: string) => (
      type === MessageType.GET_CHILD_SESSIONS
        ? { sessions: [{ ...rows[0], agent: 'postgis-specialist' }, rows[1]] }
        : {}
    ));
    renderList();
    const develop = await screen.findByRole('button', { name: /Develop/ });
    const mark = develop.querySelector('[data-identity-mark="agent"]');
    expect(mark).not.toBeNull();
    expect(mark?.getAttribute('aria-hidden')).toBe('true');
    expect(develop.getAttribute('title')).toBe('Develop · postgis-specialist');
    expect(develop.textContent).toBe('Develop');
    const test = screen.getByRole('button', { name: /^Test/ });
    expect(test.querySelector('[data-identity-mark]')).toBeNull();
  });

  it('draws no children where the list was not given them', () => {
    renderList({ children: undefined });
    expect(bridge.send).not.toHaveBeenCalled();
    expect(document.querySelector('[data-rail-child-toggle]')).toBeNull();
  });
});
