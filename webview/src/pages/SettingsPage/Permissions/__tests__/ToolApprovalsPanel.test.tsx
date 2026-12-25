import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { ToolApprovalsPanel } from '../ToolApprovalsPanel';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

type Stored = { modes: Record<string, string>; grants: Array<Record<string, string>>; notice?: string };
let stored: Stored;

const grant = (id: string, label: string, group = 'mcp') => ({
  id, group, key: `key-${id}`, label, createdAt: '2026-11-06T10:00:00Z',
});

beforeEach(() => {
  stored = { modes: {}, grants: [grant('g1', 'github · create_issue'), grant('g2', 'example.com', 'webFetch')] };
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload?: { id?: string; group?: string; mode?: string }) => {
    if (type === MessageType.GET_NATIVE_TOOL_APPROVALS) return stored;
    if (type === MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE) {
      if (payload?.mode === 'default') delete stored.modes[payload.group ?? ''];
      else stored.modes[payload?.group ?? ''] = payload?.mode ?? '';
      return { status: 'ok' };
    }
    if (type === MessageType.DELETE_NATIVE_TOOL_GRANT) {
      stored.grants = stored.grants.filter(g => g.id !== payload?.id);
      return { status: 'ok' };
    }
    throw new Error(`unexpected ${type}`);
  });
});

describe('ToolApprovalsPanel', () => {
  it('lists every group at its mode, the default when none is saved', async () => {
    stored.modes = { git: 'ask' };
    render(<ToolApprovalsPanel />);
    const git = await screen.findByRole('combobox', { name: 'Git changes' });
    await waitFor(() => expect(git).toHaveValue('ask'));
    expect(screen.getByRole('combobox', { name: 'MCP tools and resources' })).toHaveValue('default');
    expect(screen.getAllByRole('combobox')).toHaveLength(6);
  });

  it('offers "ask once, then always" only for MCP, web pages and web search', async () => {
    render(<ToolApprovalsPanel />);
    const hasAlways = (name: string) => offeredOptions(screen.getByRole('combobox', { name })).some(option => option.label === 'Ask once, then always');
    await screen.findByRole('combobox', { name: 'File edits' });
    for (const name of ['File edits', 'Commands and background processes', 'Git changes']) expect(hasAlways(name)).toBe(false);
    for (const name of ['Reading web pages', 'Web search', 'MCP tools and resources']) expect(hasAlways(name)).toBe(true);
  });

  it('tells the choices apart by their words, and says where no card appears', async () => {
    render(<ToolApprovalsPanel />);
    const mcp = await screen.findByRole('combobox', { name: 'MCP tools and resources' });
    expect(offeredOptions(mcp).map(option => option.label)).toEqual([
      'Ask every time', 'Ask, I choose on the card (default)', 'Ask once per chat', 'Ask once, then always',
    ]);
    expect(screen.getByText(/In Bypass permissions these cards do not appear; denied commands are still refused\./)).toBeInTheDocument();
  });

  it('saves a mode and reads it back', async () => {
    render(<ToolApprovalsPanel />);
    const mcp = await screen.findByRole('combobox', { name: 'MCP tools and resources' });
    chooseValue(mcp, 'always');
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE, { group: 'mcp', mode: 'always' }));
    await waitFor(() => expect(mcp).toHaveValue('always'));
    chooseValue(mcp, 'default');
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE, { group: 'mcp', mode: 'default' }));
    await waitFor(() => expect(mcp).toHaveValue('default'));
  });

  it('shows the refusal of a mode in words', async () => {
    render(<ToolApprovalsPanel />);
    const git = await screen.findByRole('combobox', { name: 'Git changes' });
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE) return { status: 'error', error: 'Refused by the core.' };
      return stored;
    });
    chooseValue(git, 'chat');
    expect(await screen.findByRole('alert')).toHaveTextContent('Refused by the core.');
  });

  it('lists the saved approvals and deletes exactly one', async () => {
    render(<ToolApprovalsPanel />);
    expect(await screen.findByText('github · create_issue')).toBeInTheDocument();
    expect(screen.getByText('example.com')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Delete: github · create_issue/ }));
    await waitFor(() => expect(screen.queryByText('github · create_issue')).toBeNull());
    expect(screen.getByText('example.com')).toBeInTheDocument();
    expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_TOOL_GRANT, { id: 'g1' });
  });

  it('says so when nothing is saved', async () => {
    stored.grants = [];
    render(<ToolApprovalsPanel />);
    expect(await screen.findByText(/Nothing yet/)).toBeInTheDocument();
  });

  it('says why the approvals could not be read, not that there are none, and offers no change', async () => {
    bridge.send.mockImplementation(async () => { throw new Error('The approvals could not be read.'); });
    render(<ToolApprovalsPanel />);
    expect(screen.queryByText(/Nothing yet/)).toBeNull();
    expect(await screen.findByRole('alert')).toHaveTextContent('The approvals could not be read.');
    expect(screen.queryByText(/Nothing yet/)).toBeNull();
    for (const select of screen.getAllByRole('combobox')) expect(select).toBeDisabled();
  });

  it('keeps the keyboard on the choice being saved and sends it once', async () => {
    render(<ToolApprovalsPanel />);
    const git = await screen.findByRole('combobox', { name: 'Git changes' });
    let done!: (value: unknown) => void;
    bridge.send.mockImplementation((type: string) => type === MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE
      ? new Promise(resolve => { done = resolve; }) : Promise.resolve(stored));
    chooseValue(git, 'chat');
    // A browser takes the focus from a control that is disabled.
    expect(git).toBeEnabled();
    chooseValue(git, 'ask');
    done({ status: 'ok' });
    await waitFor(() => expect(bridge.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_TOOL_APPROVALS)).toHaveLength(2));
    expect(bridge.send.mock.calls.filter(([type]) => type === MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE))
      .toEqual([[MessageType.UPDATE_NATIVE_TOOL_APPROVAL_MODE, { group: 'git', mode: 'chat' }]]);
  });

  it('shows the notice of a file that cannot be read and offers no change', async () => {
    stored = { modes: {}, grants: [], notice: 'native-permission-rules.json is unusable (x); no command rules, tool approval modes or saved grants apply' };
    render(<ToolApprovalsPanel />);
    expect(await screen.findByRole('status')).toHaveTextContent('unusable');
    expect(screen.queryByText(/Nothing yet/)).toBeNull();
    for (const select of screen.getAllByRole('combobox')) expect(select).toBeDisabled();
  });

  it('asks for nothing while the bridge is not connected', () => {
    bridge.isConnected = false;
    render(<ToolApprovalsPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
    expect(screen.queryByRole('combobox')).toBeNull();
  });
});
