/**
 * What the detail view says about a server's tools when the backend cannot sign
 * in on its own.
 *
 * An OAuth-protected server answers 401 to our unauthenticated `tools/list`. The
 * sign-in belongs to the Claude CLI, so there is nothing the user can retry at
 * this layer; the view explains that instead of showing the load failure it used
 * to. A real failure keeps the failure text.
 *
 * The hook is NOT mocked here: the point is the whole loop from the ACK status to
 * the rendered line.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { MessageType, McpServerStatus, McpTransportType, type McpServer } from '@/shared';

const { sendMock } = vi.hoisted(() => ({ sendMock: vi.fn() }));

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ isConnected: true, send: sendMock, subscribe: () => () => {} }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/work/proj' }),
}));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openUrl: vi.fn() }) }));

import { McpServerDetail } from '../McpServerDetail';

const NAME = 'notion';

/** A connected HTTP server with no tool list: the state that triggers the fetch. */
function makeServer(overrides: Partial<McpServer> = {}): McpServer {
  return {
    name: NAME,
    status: McpServerStatus.CONNECTED,
    scope: 'user',
    config: { type: McpTransportType.HTTP, url: 'https://mcp.example.test/mcp' },
    error: null,
    ...overrides,
  };
}

function setup(server: McpServer = makeServer()) {
  const props = {
    onBack: vi.fn(),
    onEdit: vi.fn(),
    onReconnect: vi.fn().mockResolvedValue(undefined),
    onClearAuth: vi.fn().mockResolvedValue(undefined),
    onToggleEnabled: vi.fn().mockResolvedValue(undefined),
    onRemove: vi.fn().mockResolvedValue(undefined),
  };
  return render(
    <QueryClientProvider client={createTestQueryClient()}>
      <McpServerDetail server={server} {...props} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  sendMock.mockReset();
});

describe('McpServerDetail tool list', () => {
  it('explains that the CLI owns the sign-in when the backend cannot authenticate', async () => {
    sendMock.mockResolvedValue({ status: 'needs-auth', error: 'HTTP 401' });

    setup();

    expect(
      await screen.findByText(/signs in through the Claude CLI/i),
    ).toBeTruthy();
    // The generic failure claimed something went wrong; nothing did.
    expect(screen.queryByText("Couldn't load tools")).toBeNull();
    // The request carries the workspace, which is how the backend finds a CLI to ask.
    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_MCP_SERVER_TOOLS, {
      name: NAME,
      config: expect.anything(),
      workingDir: '/work/proj',
    });
  });

  it('keeps the failure text for a real error', async () => {
    sendMock.mockResolvedValue({ status: 'error', error: 'connect ECONNREFUSED' });

    setup();

    expect(await screen.findByText("Couldn't load tools")).toBeTruthy();
    expect(screen.queryByText(/signs in through the Claude CLI/i)).toBeNull();
  });

  it('lists the tools the backend returned', async () => {
    sendMock.mockResolvedValue({ status: 'ok', tools: [{ name: 'search_pages' }] });

    setup();

    expect(await screen.findByText('View tools (1)')).toBeTruthy();
  });
});
