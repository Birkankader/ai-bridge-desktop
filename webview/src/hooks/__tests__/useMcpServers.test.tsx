/**
 * How often the MCP list is read. Each read re-runs every server's health
 * check, and a bridge request cannot be cancelled, so an action must read the
 * list once however many steps it takes.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';

const { sendMock } = vi.hoisted(() => ({ sendMock: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: sendMock }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/work/proj' }),
}));

import { useMcpServers } from '../useMcpServers';

const reads = () => sendMock.mock.calls.filter(([type]) => type === MessageType.GET_MCP_SERVERS).length;

function mount() {
  return renderHook(() => useMcpServers(), { wrapper: makeQueryWrapper(createTestQueryClient()) });
}

describe('useMcpServers reads', () => {
  beforeEach(() => {
    sendMock.mockReset();
    sendMock.mockImplementation(async (type: string) =>
      type === MessageType.GET_MCP_SERVERS
        ? { status: 'ok', servers: [{ name: 'docs', status: 'connected', scope: 'user' }] }
        : { status: 'ok' },
    );
  });

  it('reads the list once for an edit, which is a remove and an add', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(reads()).toBe(1);

    await act(async () => {
      await result.current.removeServer('docs', 'user');
      await result.current.addServer('docs', { command: 'docs-mcp' }, 'project');
      await result.current.fetch();
    });

    expect(reads()).toBe(2);
  });

  it('reads the list once after a reconnect', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));

    await act(async () => {
      await result.current.reconnect('docs');
      await result.current.fetch();
    });

    expect(reads()).toBe(2);
  });

  it('reads the list again by itself after a toggle', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));

    await act(async () => { await result.current.setEnabled('docs', false); });

    await waitFor(() => expect(reads()).toBe(2));
  });
});
