import { act, fireEvent, cleanup, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RuntimeMcpModal } from '@/components/McpModal/RuntimeMcpModal';
import { McpServersPanel } from '@/pages/SettingsPage/McpServersPanel';
import { MessageType, NATIVE_MCP_AUTH_TIMEOUT_MS, NATIVE_MCP_DISCOVERY_TIMEOUT_MS, type NativeMcpServer } from '@/shared';
import { Route } from '@/router';
import { OPEN_SETTINGS_EVENT, type OpenSettingsDetail } from '@/utils/openSettingsAt';

const state = vi.hoisted(() => ({ send: vi.fn(), claude: vi.fn(), updateSetting: vi.fn(), codeMode: false, runtime: 'native', handlers: new Map<string, (message: IPCMessage) => void>() }));
vi.mock('@/contexts/BridgeContext', () => {
  const bridge = { send: state.send,
    subscribe: (type: string, handler: (message: IPCMessage) => void) => { state.handlers.set(type, handler); return () => state.handlers.delete(type); } };
  return { useBridgeContext: () => bridge };
});
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: { harness: state.runtime }, updateSettingWithScope: state.updateSetting }) }));
vi.mock('@/components/McpModal', () => ({ McpModal: () => { state.claude(); return <p>Claude MCP route</p>; } }));

const disabled: NativeMcpServer = { id: 'server-1', name: 'Local service', revision: 'revision-1', enabled: false, status: 'disabled',
  config: { type: 'http', url: 'https://example.test/mcp', headers: { Authorization: { environmentVariable: 'MCP_TOKEN', prefix: 'Bearer ' } } } };
let servers: NativeMcpServer[];
function deferred() { let resolve!: (value: unknown) => void; const promise = new Promise(yes => { resolve = yes; }); return { promise, resolve }; }
beforeEach(() => {
  servers = [disabled]; state.send.mockReset(); state.claude.mockReset(); state.handlers.clear(); state.runtime = 'native';
  state.codeMode = false; state.updateSetting.mockReset();
  state.updateSetting.mockImplementation(async (_key: string, value: boolean) => { state.codeMode = value; });
  state.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_MCP_SERVERS) return { servers, configPath: '/home/.ai-bridge/native-mcp.json', supportedProtocolVersions: ['2025-11-25'], codeMode: state.codeMode };
    if (type === MessageType.SET_NATIVE_MCP_SERVER_ENABLED) { servers = [{ ...servers[0], enabled: payload.enabled as boolean, status: payload.enabled ? 'idle' : 'disabled' }]; return { status: 'ok', server: servers[0] }; }
    if (type === MessageType.CREATE_NATIVE_MCP_SERVER) { servers = [...servers, { ...disabled, id: 'new', name: payload.name as string, config: payload.config as NativeMcpServer['config'] }]; return { status: 'ok', server: servers[1] }; }
    if (type === MessageType.DELETE_NATIVE_MCP_SERVER) { servers = []; return { status: 'ok', serverId: payload.serverId }; }
    return { status: 'ok' };
  });
});
afterEach(cleanup);

describe('native MCP route', () => {
  it('mounts native config without any Claude hook or discovery and offers the settings runtime selector', async () => {
    render(<McpServersPanel />);
    expect(await screen.findByText('Local service')).toBeVisible();
    const runtime = screen.getByRole('tablist', { name: 'Agent runtime' });
    expect(within(runtime).getByRole('tab', { name: 'AI Bridge' })).toHaveAttribute('aria-selected', 'true');
    expect(state.send.mock.calls.map(([type]) => type)).toEqual([MessageType.GET_NATIVE_MCP_SERVERS]);
    expect(state.claude).not.toHaveBeenCalled();
    expect(screen.getByText(/2026-only servers/)).not.toBeVisible();
    fireEvent.click(screen.getByText('Storage and protocol support'));
    expect(screen.getByText(/2026-only servers/)).toBeVisible();
    const user = userEvent.setup();
    await user.click(within(runtime).getByRole('tab', { name: 'Claude Code' }));
    expect(screen.getByText('Claude MCP route')).toBeVisible();
    expect(state.claude).toHaveBeenCalled();
  });
  it('shows the Code Mode setting off by default and writes it to the global file', async () => {
    render(<RuntimeMcpModal runtime="native" onClose={vi.fn()} />);
    const toggle = await screen.findByRole('switch', { name: 'Code Mode' });
    await waitFor(() => expect(toggle).toBeEnabled());
    expect(toggle).not.toBeChecked();
    await userEvent.setup().click(toggle);
    expect(state.updateSetting).toHaveBeenCalledWith('mcpCodeMode', true, 'global');
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Code Mode' })).toBeChecked());
  });
  it('says that none is the user\'s own and leads to the plugins, whose servers are not listed here', async () => {
    servers = [];
    const order: string[] = [];
    const onOpen = (event: Event) => { order.push((event as CustomEvent<OpenSettingsDetail>).detail.route); };
    window.addEventListener(OPEN_SETTINGS_EVENT, onOpen);
    render(<RuntimeMcpModal runtime="native" onClose={() => { order.push('closed'); }} />);
    expect(await screen.findByText(/^You have not added a server\. The servers of AI Bridge's plugins are on the .+ page\.$/)).toBeVisible();
    await userEvent.setup().click(screen.getByRole('button', { name: 'Open Plugins' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, onOpen);
    // The dialog of a chat is gone before the page behind it changes.
    expect(order).toEqual(['closed', Route.SETTINGS_PLUGINS]);
  });
  it('keeps that way to the plugins under the user\'s servers, and Code Mode under both', async () => {
    render(<McpServersPanel />);
    const card = await screen.findByText('Local service');
    const line = screen.getByText(/^The servers of AI Bridge's plugins are on the .+ page\.$/);
    const mode = screen.getByRole('switch', { name: 'Code Mode' });
    expect(card.compareDocumentPosition(line) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(line.compareDocumentPosition(mode) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
  it('does not call a list it could not read empty', async () => {
    state.send.mockImplementation(async () => ({ status: 'error', error: 'native-mcp.json could not be read' }));
    render(<McpServersPanel />);
    expect(await screen.findByRole('alert')).toHaveTextContent('native-mcp.json could not be read');
    expect(screen.queryByText(/You have not added a server/)).not.toBeInTheDocument();
  });
  it('uses the actual chat runtime even when the configured runtime is Claude', async () => {
    state.runtime = 'claude';
    render(<RuntimeMcpModal runtime="native" onClose={vi.fn()} />);
    expect(await screen.findByText('Local service')).toBeVisible();
    expect(state.claude).not.toHaveBeenCalled();
    expect(state.send.mock.calls.map(([type]) => type)).toEqual([MessageType.GET_NATIVE_MCP_SERVERS]);
  });
  it('shows discovered resources and a resource discovery error beside the tool catalogue', async () => {
    servers = [
      { ...disabled, id: 'server-a', name: 'Resource server', enabled: true, status: 'ready', tools: [{ name: 'external/mutate' }],
        resources: [{ uri: 'fixture://a', name: 'Alpha' }, { uri: 'fixture://b', name: 'Binary' }], prompts: [{ name: 'review' }] },
      { ...disabled, id: 'server-b', name: 'Broken resources', enabled: true, status: 'ready', tools: [{ name: 'other' }],
        resources: [], resourcesError: 'MCP resources/list returned a protocol error; inspect original discovery' },
    ];
    render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    expect(await screen.findByText('Original resources (2)')).toBeVisible();
    expect(screen.getByText(/fixture:\/\/a/)).toBeInTheDocument();
    expect(screen.getByText('MCP resources/list returned a protocol error; inspect original discovery')).toBeVisible();
    expect(screen.getAllByText('Original tools (1)')).toHaveLength(2);
    expect(screen.getByText('Original prompts (1)')).toBeInTheDocument();
  });
  it('offers OAuth sign-in only for a needs-auth server and cancels the exact flow', async () => {
    servers = [{ ...disabled, enabled: true, status: 'needs-auth' }];
    const pending = deferred();
    state.send.mockImplementation((type: string) => {
      if (type === MessageType.GET_NATIVE_MCP_SERVERS) return Promise.resolve({ servers, configPath: '/cfg', supportedProtocolVersions: ['2025-11-25'] });
      if (type === MessageType.AUTHENTICATE_NATIVE_MCP_SERVER) return pending.promise;
      return Promise.resolve({ status: 'ok' });
    });
    const user = userEvent.setup();
    render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: 'Sign in…' }));
    await waitFor(() => expect(state.send).toHaveBeenCalledWith(MessageType.AUTHENTICATE_NATIVE_MCP_SERVER,
      { serverId: 'server-1', revision: 'revision-1' }, { timeout: NATIVE_MCP_AUTH_TIMEOUT_MS }));
    expect(await screen.findByText('Complete the sign-in in your browser, then return here.')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancel sign-in' }));
    expect(state.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_MCP_AUTHENTICATION, { serverId: 'server-1' });
    await act(async () => pending.resolve({ status: 'ok' }));
  });
  it('saves a disabled server without enabling, discovery, installation or network probes', async () => {
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: 'Add server' }));
    expect(screen.getByText('A saved server does not run until you press Enable.')).toBeVisible();
    expect(screen.getByRole('combobox', { name: 'Connection type' })).toBeVisible();
    await user.type(screen.getByRole('textbox', { name: 'Server name' }), 'New service');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Enter the server URL.');
    expect(state.send).not.toHaveBeenCalledWith(MessageType.CREATE_NATIVE_MCP_SERVER, expect.anything());
    await user.type(screen.getByRole('textbox', { name: 'Server URL' }), 'https://example.com/mcp');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('New service')).toBeVisible();
    expect(state.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_MCP_SERVER, { name: 'New service', config: { type: 'http', url: 'https://example.com/mcp', headers: {} } });
    expect(state.send.mock.calls.every(([type]) => [MessageType.GET_NATIVE_MCP_SERVERS, MessageType.CREATE_NATIVE_MCP_SERVER].includes(type))).toBe(true);
  });
  it('puts the keyboard into the form, and back on the button that opened it', async () => {
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: 'Edit' }));
    expect(screen.getByRole('textbox', { name: 'Server name' })).toHaveFocus();
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByRole('button', { name: 'Edit' })).toHaveFocus();
    // Saved with new settings, the server has a new card: on from the button that adds one.
    const base = state.send.getMockImplementation()!;
    state.send.mockImplementation((type, payload) => {
      if (type !== MessageType.UPDATE_NATIVE_MCP_SERVER) return base(type, payload);
      servers = [{ ...disabled, revision: 'revision-2' }];
      return Promise.resolve({ status: 'ok' });
    });
    await user.click(screen.getByRole('button', { name: 'Edit' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Server name' })).not.toBeInTheDocument());
    expect(screen.getByRole('button', { name: 'Add server' })).toHaveFocus();
  });
  it('keeps the keyboard at Enable while its question opens, is refused or is answered', async () => {
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    const card = await screen.findByRole('group', { name: 'Local service' });
    const enable = within(card).getByRole('button', { name: 'Enable…' });
    expect(enable).toHaveAttribute('aria-expanded', 'false');
    await user.click(enable);
    expect(enable).toHaveAttribute('aria-expanded', 'true');
    await user.click(within(card).getByRole('button', { name: 'Cancel' }));
    expect(enable).toHaveAttribute('aria-expanded', 'false');
    expect(enable).toHaveFocus();
    await user.click(enable);
    await user.click(within(card).getByRole('button', { name: 'Enable this exact configuration' }));
    await waitFor(() => expect(within(card).getByRole('button', { name: 'Disable' })).toHaveFocus());
  });
  it('requires explicit Enable of the exact public config and revision before testing', async () => {
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    expect(await screen.findByRole('button', { name: 'Test & discover' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Enable…' }));
    expect(screen.getByText(/Tool calls follow the chat's mode\./, { selector: 'section p' })).toBeVisible();
    expect(screen.getByText(/"environmentVariable": "MCP_TOKEN"/)).toBeVisible();
    expect(state.send.mock.calls.map(([type]) => type)).toEqual([MessageType.GET_NATIVE_MCP_SERVERS]);
    await user.click(screen.getByRole('button', { name: 'Enable this exact configuration' }));
    expect(state.send).toHaveBeenCalledWith(MessageType.SET_NATIVE_MCP_SERVER_ENABLED, { serverId: 'server-1', revision: 'revision-1', enabled: true });
    expect(await screen.findByRole('button', { name: 'Test & discover' })).toBeEnabled();
  });
  it('cancels the exact in-flight discovery independently and waits for completion before allowing another', async () => {
    servers = [{ ...disabled, enabled: true, status: 'idle' }]; const pending = deferred();
    const base = state.send.getMockImplementation()!;
    state.send.mockImplementation((type, payload, options) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER ? pending.promise : base(type, payload, options));
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: 'Test & discover' }));
    const discovery = state.send.mock.calls.find(([type]) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER)!;
    expect(discovery[1]).toMatchObject({ serverId: 'server-1', revision: 'revision-1', discoveryId: expect.any(String) });
    expect(discovery[2]).toEqual({ timeout: NATIVE_MCP_DISCOVERY_TIMEOUT_MS });
    await user.click(screen.getByRole('button', { name: 'Cancel discovery' }));
    expect(state.send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_MCP_DISCOVERY, { serverId: 'server-1', discoveryId: discovery[1].discoveryId });
    expect(screen.getByRole('button', { name: 'Test & discover' })).toBeDisabled();
    await act(async () => pending.resolve({ status: 'ok' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Test & discover' })).toBeEnabled());
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER)).toHaveLength(1);
  });
  it('preserves a failed edit and stale revision error without enabling or retrying it', async () => {
    const base = state.send.getMockImplementation()!;
    state.send.mockImplementation((type, payload) => type === MessageType.UPDATE_NATIVE_MCP_SERVER ? Promise.resolve({ status: 'error', error: 'Configuration revision is stale' }) : base(type, payload));
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    await user.click(await screen.findByRole('button', { name: 'Edit' }));
    await user.clear(screen.getByRole('textbox', { name: 'Server name' }));
    await user.type(screen.getByRole('textbox', { name: 'Server name' }), 'Edited');
    const url = screen.getByRole('textbox', { name: 'Server URL' });
    await user.clear(url);
    await user.type(url, 'https://other.example/mcp');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Configuration revision is stale');
    expect(screen.getByRole('textbox', { name: 'Server name' })).toHaveValue('Edited');
    expect(state.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MCP_SERVER, { serverId: 'server-1', revision: 'revision-1', name: 'Edited', config: { ...disabled.config, url: 'https://other.example/mcp' } });
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.UPDATE_NATIVE_MCP_SERVER)).toHaveLength(1);
  });
  it.each(['failed', 'ready'] as const)('ignores a stale discovery ID in a %s record so editing and retry remain available', async status => {
    servers = [{ ...disabled, enabled: true, status, discoveryId: 'finished-discovery' }];
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    expect(await screen.findByRole('button', { name: 'Test & discover' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Edit' })).toBeEnabled();
    expect(screen.queryByRole('button', { name: 'Cancel discovery' })).not.toBeInTheDocument();
    expect(screen.queryByText('Discovering…')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Edit' }));
    expect(screen.getByRole('textbox', { name: 'Server name' })).toHaveValue('Local service');
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    await user.click(screen.getByRole('button', { name: 'Test & discover' }));
    const discovery = state.send.mock.calls.find(([type]) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER)!;
    expect(discovery[1]).toMatchObject({ serverId: 'server-1', revision: 'revision-1', discoveryId: expect.any(String) });
    expect(discovery[1].discoveryId).not.toBe('finished-discovery');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Test & discover' })).toBeEnabled());
    expect(screen.queryByRole('button', { name: 'Cancel discovery' })).not.toBeInTheDocument();
  });
  it('surfaces discovery errors and refreshes config pushes without rediscovery', async () => {
    servers = [{ ...disabled, enabled: true, status: 'failed', error: 'Unsupported protocol version: 2026-07-28' }];
    const base = state.send.getMockImplementation()!;
    state.send.mockImplementation((type, payload) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER ? Promise.reject(new Error('Connection timed out')) : base(type, payload));
    const user = userEvent.setup(); render(<RuntimeMcpModal runtime="native" embedded onClose={vi.fn()} />);
    expect(await screen.findByText('Unsupported protocol version: 2026-07-28')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Test & discover' }));
    expect(await screen.findByText('Connection timed out')).toBeVisible();
    act(() => state.handlers.get(MessageType.NATIVE_MCP_SERVERS_UPDATED)?.({ type: MessageType.NATIVE_MCP_SERVERS_UPDATED } as IPCMessage));
    await waitFor(() => expect(state.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_MCP_SERVERS)).toHaveLength(3));
    expect(state.send.mock.calls.filter(([type]) => type === MessageType.DISCOVER_NATIVE_MCP_SERVER)).toHaveLength(1);
  });
});
