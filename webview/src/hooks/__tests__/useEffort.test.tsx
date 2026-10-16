import { beforeEach, afterEach, describe, it, expect, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { EffortSelect } from '@/components/EffortSlider/EffortSelect';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { useEffort } from '../useEffort';
import { i18n } from '@/i18n';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), subscribe: vi.fn(), saveClaude: vi.fn(), refreshClaude: vi.fn(),
  workingDir: '/project' as string | null, model: 'opus', ultracode: false,
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: mocks.workingDir }) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => mocks.model }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { models: [
  { value: 'opus', displayName: 'Opus', supportsEffort: true, supportedEffortLevels: ['low', 'medium', 'high', 'xhigh', 'max'] },
  { value: 'haiku', displayName: 'Haiku', supportsEffort: false },
] } } } }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({
  settings: { effortLevel: 'medium', ultracode: mocks.ultracode }, overrides: [],
  updateSettingWithScope: mocks.saveClaude, refreshSettings: mocks.refreshClaude,
}) }));

let captured: ReturnType<typeof useEffort>;
function Probe() { captured = useEffort(); return null; }
function mount() {
  const client = createTestQueryClient();
  const children = <QueryClientProvider client={client}><SettingsProvider><EffortSelect /><Probe /></SettingsProvider></QueryClientProvider>;
  return { client, ...render(children), rerenderControl: () => children };
}
const saves = () => mocks.send.mock.calls.filter(([type]) => type === MessageType.SAVE_SETTINGS);
const gets = () => mocks.send.mock.calls.filter(([type, payload]) => type === MessageType.GET_SETTINGS && !payload.scope);
let stored: string;
let saveGate: (() => Promise<void>) | null;
let push: ((message: { payload: Record<string, unknown> }) => void) | null;

beforeEach(() => {
  vi.clearAllMocks(); localStorage.clear();
  mocks.workingDir = '/project'; mocks.model = 'opus'; mocks.ultracode = false;
  stored = 'high'; saveGate = null; push = null;
  mocks.saveClaude.mockResolvedValue(undefined); mocks.refreshClaude.mockResolvedValue(undefined);
  mocks.subscribe.mockImplementation((type, handler) => { if (type === MessageType.SETTINGS_CHANGED) push = handler; return () => {}; });
  mocks.send.mockImplementation(async (type, payload) => {
    if (type === MessageType.GET_SETTINGS) return { status: 'ok', settings: { ...DEFAULT_SETTINGS, reasoningEffort: stored }, overrides: ['reasoningEffort'] };
    if (type === MessageType.SAVE_SETTINGS) {
      if (saveGate) await saveGate();
      stored = payload.value;
      return { status: 'ok' };
    }
    return { status: 'ok' };
  });
});
afterEach(async () => { await i18n.changeLanguage('en'); });

describe('effort choice through the actual settings provider', () => {
  it('saves CLI-advertised max privately to the project even while the settings page scope is global', async () => {
    mount();
    const select = await screen.findByRole('combobox', { name: 'Thinking level' });
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'max' } });
    await waitFor(() => expect(select).toBeEnabled());
    expect(saves()[0][1]).toEqual({ key: SettingKey.REASONING_EFFORT, value: 'max', scope: 'project', workingDir: '/project' });
    expect(select).toHaveValue('max');
    expect(mocks.saveClaude).not.toHaveBeenCalled();
  });

  it('persists explicit Auto rather than deleting the project override and revealing global high', async () => {
    mount(); const select = screen.getByRole('combobox');
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'auto' } });
    await waitFor(() => expect(select).toBeEnabled());
    expect(saves()[0][1]).toMatchObject({ value: 'auto', scope: 'project' });
    expect(select).toHaveValue('auto');
  });

  it('uses global scope only without a project', async () => {
    mocks.workingDir = null;
    mount(); const select = screen.getByRole('combobox');
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'low' } });
    await waitFor(() => expect(select).toBeEnabled());
    expect(saves()[0][1]).toMatchObject({ value: 'low', scope: 'global', workingDir: null });
  });

  it('rolls back a failed save and displays the failure', async () => {
    saveGate = async () => { throw new Error('Permission denied'); };
    mount(); const select = screen.getByRole('combobox');
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'low' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save');
    expect(select).toHaveValue('high'); expect(select).toBeEnabled();
  });

  it('restores private effort if enabling the workflow flag fails after pinning xhigh', async () => {
    mocks.saveClaude.mockRejectedValue(new Error('Provider settings are read-only'));
    mount(); const select = screen.getByRole('combobox');
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'ultracode' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save');
    expect(saves().map((call) => call[1].value)).toEqual(['xhigh', 'high']);
    expect(select).toHaveValue('high');
  });

  it('restores an inherited workflow flag if clearing it succeeds but the private save fails', async () => {
    mocks.ultracode = true;
    saveGate = async () => { throw new Error('Private settings are read-only'); };
    mount(); const select = screen.getByRole('combobox');
    await waitFor(() => expect(select).toHaveValue('ultracode'));
    fireEvent.change(select, { target: { value: 'auto' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not save');
    expect(mocks.saveClaude.mock.calls.map((call) => call.slice(0, 3))).toEqual([
      ['ultracode', false, 'project'], ['ultracode', null, 'project'],
    ]);
    expect(select).toHaveValue('ultracode');
  });

  it('blocks overlapping choices from separate hook consumers until the first save settles', async () => {
    let release!: () => void;
    saveGate = () => new Promise<void>((resolve) => { release = resolve; });
    mount(); await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('high'));
    act(() => { captured.setLevel('low'); captured.setLevel('max'); });
    expect(screen.getByRole('combobox')).toBeDisabled();
    expect(saves()).toHaveLength(1);
    await act(async () => { release(); });
    await waitFor(() => expect(screen.getByRole('combobox')).toBeEnabled());
    expect(screen.getByRole('combobox')).toHaveValue('low');
  });

  it('disables unsupported models and rechecks capability when the model changes', async () => {
    mocks.model = 'haiku';
    const view = mount();
    expect(screen.getByRole('combobox')).toBeDisabled();
    expect(screen.getByText(/does not advertise/)).toBeInTheDocument();
    act(() => captured.setLevel('high')); expect(saves()).toHaveLength(0);
    mocks.model = 'opus';
    view.rerender(<QueryClientProvider client={view.client}><SettingsProvider><EffortSelect /><Probe /></SettingsProvider></QueryClientProvider>);
    await waitFor(() => expect(screen.getByRole('combobox')).toBeEnabled());
    expect(screen.getByRole('option', { name: 'Max' })).toBeInTheDocument();
  });

  it('uses Turkish labels without changing the CLI values', async () => {
    await i18n.changeLanguage('tr'); mount();
    const select = screen.getByRole('combobox', { name: 'Düşünme düzeyi' });
    expect(screen.getByRole('option', { name: 'Otomatik' })).toHaveValue('auto');
    expect(screen.getByRole('option', { name: 'Çok yüksek' })).toHaveValue('xhigh');
    await waitFor(() => expect(select).toHaveValue('high'));
    fireEvent.change(select, { target: { value: 'xhigh' } });
    await waitFor(() => expect(select).toBeEnabled());
    expect(saves()[0][1]).toMatchObject({ value: 'xhigh' });
    expect(captured.def.label).toBe('Çok yüksek');
  });

  it('explicitly disables a globally enabled ultracode flag for a project before setting effort', async () => {
    mocks.ultracode = true; mount();
    await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('ultracode'));
    fireEvent.change(screen.getByRole('combobox'), { target: { value: 'auto' } });
    await waitFor(() => expect(saves()).toHaveLength(1));
    expect(mocks.saveClaude).toHaveBeenCalledWith('ultracode', false, 'project', { throwOnError: true });
    expect(saves()[0][1]).toMatchObject({ value: 'auto' });
  });

  it.each([{ workingDir: '/other-project' }, {}])('refetches its own project for a foreign or legacy settings push: %j', async (identity) => {
    mount(); await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('high'));
    const before = gets().length;
    act(() => push!({ payload: { ...identity, settings: { ...DEFAULT_SETTINGS, reasoningEffort: 'low' } } }));
    expect(screen.getByRole('combobox')).toHaveValue('high');
    await waitFor(() => expect(gets().length).toBeGreaterThan(before));
    expect(gets()[gets().length - 1]?.[1]).toEqual({ workingDir: '/project' });
  });

  it('applies a matching-project push without a redundant request', async () => {
    mount(); await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('high'));
    const before = gets().length;
    act(() => push!({ payload: { workingDir: '/project', settings: { ...DEFAULT_SETTINGS, reasoningEffort: 'low' }, overrides: ['reasoningEffort'] } }));
    await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('low')); expect(gets()).toHaveLength(before);
  });
});
