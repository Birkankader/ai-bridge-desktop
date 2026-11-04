import { act, renderHook, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import type { SessionMetaDto } from '@/dto';

const bridge = vi.hoisted(() => {
  const handlers = new Map<string, (message: { payload: unknown }) => void>();
  return {
    handlers,
    subscribe: (type: string, handler: (message: { payload: unknown }) => void) => {
      handlers.set(type, handler);
      return () => { handlers.delete(type); };
    },
  };
});
const index = vi.hoisted(() => vi.fn());
const api = vi.hoisted(() => ({ sessions: { index } }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ subscribe: bridge.subscribe, isConnected: true }) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => null }));

import { useEnvironmentSessions } from '../useEnvironmentSessions';

const chats = (from: number, count: number) =>
  Array.from({ length: count }, (_, i) => ({ id: `chat-${from + i}`, title: `Chat ${from + i}` }) as unknown as SessionMetaDto);

// E7: a push about any chat reloaded the first page, so a list opened further fell back to 20 rows.
describe('the chats of another environment', () => {
  it('keeps every row the user opened when a push reloads the list', async () => {
    index.mockImplementation(async (_project: string, _nested: boolean, page: { offset?: number; limit: number }) => {
      const from = page.offset ?? 0;
      const all = chats(0, 50);
      const rows = all.slice(from, from + page.limit);
      return { sessions: rows, hasMore: from + page.limit < all.length, nextOffset: from + rows.length };
    });
    const environment = { mainProject: '/project', workspace: null } as never;
    const { result } = renderHook(() => useEnvironmentSessions(environment, false));
    await waitFor(() => expect(result.current.sessions).toHaveLength(20));
    await act(async () => { await result.current.loadMore(); });
    expect(result.current.sessions).toHaveLength(40);
    await act(async () => {
      bridge.handlers.get(MessageType.SESSIONS_UPDATED)?.({ payload: { action: 'upsert', session: { sessionId: 'chat-3', sessionDir: '/project' } } });
    });
    await waitFor(() => expect(index).toHaveBeenLastCalledWith('/project', false, { limit: 40 }, null));
    expect(result.current.sessions).toHaveLength(40);
    expect(result.current.hasMore).toBe(true);
  });
});
