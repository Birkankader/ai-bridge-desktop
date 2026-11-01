import { act, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

const { mockSend } = vi.hoisted(() => ({ mockSend: vi.fn() }));
let connected = true;
let workingDirectory = '/one';
let changedHandler: ((message: { payload: unknown }) => void) | undefined;
const subscribe = vi.fn((type: string, handler: (message: { payload: unknown }) => void) => {
  if (type === MessageType.CLAUDE_SETTINGS_CHANGED) changedHandler = handler;
  return () => { changedHandler = undefined; };
});

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: connected, send: mockSend, subscribe }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory }),
}));

import { ClaudeSettingsProvider, useClaudeSettings } from '../ClaudeSettingsContext';
import { useWorkingDir } from '../WorkingDirContext';
import { ResponseLanguageInput } from '@/pages/SettingsPage/Chat/ResponseLanguageInput';

type Scope = 'global' | 'project';
type Values = Record<string, unknown>;
interface Snapshot { settings: Values; overrides: string[] }
interface Save {
  payload: { key: string; value: unknown; scope: Scope; workingDir: string };
  resolve: (response: { status: string; error?: string }) => void;
}

let layers: Record<string, Record<Scope, Values>>;
let saves: Save[];
const queryKey = (view: Scope | 'merged', dir = '/one') => [MessageType.GET_CLAUDE_SETTINGS, view, dir];

function response(view: Scope | 'merged', dir = '/one'): Snapshot {
  const state = layers[dir];
  return {
    settings: view === 'merged' ? { ...state.global, ...state.project } : { ...state[view] },
    overrides: view === 'merged' ? Object.keys(state.project) : [],
  };
}

function seededClient() {
  const client = createTestQueryClient();
  for (const dir of Object.keys(layers)) {
    for (const view of ['merged', 'global', 'project'] as const) {
      client.setQueryData(queryKey(view, dir), response(view, dir));
    }
  }
  return client;
}

function setup() {
  const client = seededClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>
      <ClaudeSettingsProvider>{children}</ClaudeSettingsProvider>
    </QueryClientProvider>
  );
  return { ...renderHook(() => useClaudeSettings(), { wrapper }), client };
}

// Same editor lifetime boundary as GeneralSettings; persistence is the actual
// context implementation, so changing scope also changes the writer's closure.
function LanguageSettingsProbe() {
  const { scope, setScope } = useClaudeSettings();
  const { workingDirectory: directory } = useWorkingDir();
  return <>
    <button onClick={() => setScope('project')}>Project scope</button>
    <LanguageSetting key={JSON.stringify([scope, directory])} />
  </>;
}

function LanguageSetting() {
  const { scopeSettings, updateSetting } = useClaudeSettings();
  return <ResponseLanguageInput value={scopeSettings.language ?? ''}
    onSave={value => updateSetting('language', value || null)} />;
}

async function finish(index: number, error?: string) {
  await act(async () => {
    const save = saves[index];
    if (!error) {
      const { key, value, scope, workingDir } = save.payload;
      if (value == null) delete layers[workingDir][scope][key];
      else layers[workingDir][scope][key] = value;
    }
    save.resolve(error ? { status: 'error', error } : { status: 'ok' });
  });
}

describe('ClaudeSettingsContext saves', () => {
  beforeEach(() => {
    connected = true;
    workingDirectory = '/one';
    changedHandler = undefined;
    saves = [];
    layers = {
      '/one': { global: { language: 'english', model: 'global-model', fastMode: false }, project: {} },
      '/two': { global: { language: 'english' }, project: { language: 'german' } },
    };
    mockSend.mockReset();
    mockSend.mockImplementation((type: string, payload: Save['payload']) => {
      if (type === MessageType.SAVE_CLAUDE_SETTINGS) {
        return new Promise(resolve => saves.push({ payload, resolve }));
      }
      return Promise.resolve(response(payload.scope ?? 'merged', payload.workingDir));
    });
    vi.spyOn(console, 'warn').mockImplementation(() => {});
  });

  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); });

  it('updates the raw editing scope and effective value before the save is acknowledged', async () => {
    const { result } = setup();
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });

    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('turkish'));
    expect(result.current.settings.language).toBe('turkish');

    await finish(0);
    await saved;
    expect(result.current.scopeSettings.language).toBe('turkish');
  });

  it('keeps a project override effective while saving its global value', async () => {
    layers['/one'].project.language = 'spanish';
    const { result } = setup();
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });

    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('turkish'));
    expect(result.current.settings.language).toBe('spanish');
    expect(result.current.overrides).toContain('language');
    await finish(0);
    await saved;
    expect(result.current.settings.language).toBe('spanish');
  });

  it('rolls back only the failed field while another field is still saving', async () => {
    const { result, client } = setup();
    let failed!: Promise<unknown>;
    let saved!: Promise<void>;
    act(() => {
      failed = result.current.updateSetting('language', 'turkish').catch(error => error);
      saved = result.current.updateSetting('fastMode', true);
    });
    await waitFor(() => expect(saves).toHaveLength(2));
    const languageIndex = saves.findIndex(save => save.payload.key === 'language');
    const fastIndex = saves.findIndex(save => save.payload.key === 'fastMode');

    await finish(languageIndex, 'disk full');
    expect(await failed).toEqual(new Error('disk full'));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('english'));
    expect(result.current.scopeSettings.fastMode).toBe(true);
    expect(result.current.settings.fastMode).toBe(true);
    expect(client.getQueryData<Snapshot>(queryKey('global'))?.settings.fastMode).toBe(true);

    await finish(fastIndex);
    await saved;
  });

  it.each([true, false])('serializes repeated writes and rebases failure on the last confirmed value (first fails: %s)', async firstFails => {
    const { result } = setup();
    let first!: Promise<unknown>;
    let second!: Promise<unknown>;
    act(() => {
      first = result.current.updateSetting('language', 'turkish').catch(error => error);
      second = result.current.updateSetting('language', 'french').catch(error => error);
    });
    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('french'));
    expect(saves[0].payload.value).toBe('turkish');

    await finish(0, firstFails ? 'first failed' : undefined);
    await first;
    await waitFor(() => expect(saves).toHaveLength(2));
    expect(saves[1].payload.value).toBe('french');
    expect(result.current.scopeSettings.language).toBe('french');
    expect(result.current.settings.language).toBe('french');

    await finish(1, 'second failed');
    expect(await second).toEqual(new Error('second failed'));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe(firstFails ? 'english' : 'turkish'));
    expect(result.current.settings.language).toBe(firstFails ? 'english' : 'turkish');
  });

  it('removes a null project value and immediately inherits the global value', async () => {
    layers['/one'].project.model = 'project-model';
    const { result } = setup();
    act(() => { result.current.setScope('project'); });
    await waitFor(() => expect(result.current.scopeSettings.model).toBe('project-model'));
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('model', null); });

    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.scopeSettings).not.toHaveProperty('model'));
    expect(result.current.settings.model).toBe('global-model');
    expect(result.current.overrides).not.toContain('model');
    expect(saves[0].payload).toMatchObject({ scope: 'project', value: null });
    await finish(0);
    await saved;
  });

  it('loads an uncached raw project layer without replacing its other fields', async () => {
    layers['/one'].project = { language: 'spanish', respectGitignore: false };
    const { result, client } = setup();
    client.removeQueries({ queryKey: queryKey('project'), exact: true });
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });
    await waitFor(() => expect(saves).toHaveLength(1));
    expect(client.getQueryData<Snapshot>(queryKey('project'))?.settings).toEqual({ language: 'spanish', respectGitignore: false });
    expect(result.current.settings.language).toBe('spanish');
    await finish(0);
    await saved;
  });

  it('respects a project override added externally after the raw cache was loaded', async () => {
    const { result } = setup();
    layers['/one'].project.language = 'spanish';
    act(() => {
      changedHandler!({ payload: response('merged') });
    });
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });
    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('turkish'));
    expect(result.current.settings.language).toBe('spanish');
    expect(result.current.overrides).toContain('language');
    await finish(0);
    await saved;
  });

  it('serializes global and project writes to the same field and restores inheritance if the project save fails', async () => {
    const { result } = setup();
    let global!: Promise<void>;
    let project!: Promise<unknown>;
    act(() => {
      global = result.current.updateSettingWithScope('language', 'turkish', 'global', { throwOnError: true });
      project = result.current.updateSettingWithScope('language', 'spanish', 'project', { throwOnError: true }).catch(error => error);
    });
    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.settings.language).toBe('spanish'));
    expect(result.current.scopeSettings.language).toBe('turkish');
    expect(result.current.overrides).toContain('language');
    await finish(0);
    await global;
    await waitFor(() => expect(saves).toHaveLength(2));
    await finish(1, 'project read-only');
    expect(await project).toEqual(new Error('project read-only'));
    await waitFor(() => expect(result.current.settings.language).toBe('turkish'));
    expect(result.current.overrides).not.toContain('language');
  });

  it('restores the raw project key and override marker when resetting fails', async () => {
    layers['/one'].project.language = 'spanish';
    const { result } = setup();
    act(() => { result.current.setScope('project'); });
    let reset!: Promise<void>;
    act(() => { reset = result.current.resetToGlobal('language'); });
    await waitFor(() => expect(saves).toHaveLength(1));
    await waitFor(() => expect(result.current.settings.language).toBe('english'));

    await finish(0, 'permission denied');
    await reset;
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('spanish'));
    expect(result.current.settings.language).toBe('spanish');
    expect(result.current.overrides).toContain('language');
  });

  it('keeps the latest pending value when an earlier save broadcasts its settings', async () => {
    const { result } = setup();
    let first!: Promise<void>;
    let second!: Promise<void>;
    act(() => {
      first = result.current.updateSetting('language', 'turkish');
      second = result.current.updateSetting('language', 'french');
    });
    await waitFor(() => expect(saves).toHaveLength(1));
    act(() => {
      changedHandler!({ payload: { settings: { language: 'turkish' }, overrides: [] } });
    });
    await waitFor(() => expect(result.current.settings.language).toBe('french'));
    await finish(0);
    await first;
    await waitFor(() => expect(saves).toHaveLength(2));
    await finish(1);
    await second;
  });

  it('keeps an in-flight save bound to its original scope and directory', async () => {
    layers['/one'].project.language = 'spanish';
    const { result, rerender, client } = setup();
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });
    await waitFor(() => expect(saves).toHaveLength(1));
    act(() => { result.current.setScope('project'); });
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('spanish'));
    workingDirectory = '/two';
    rerender();
    await waitFor(() => expect(result.current.scopeSettings.language).toBe('german'));
    mockSend.mockClear();

    await finish(0);
    await saved;
    expect(saves[0].payload).toMatchObject({ scope: 'global', workingDir: '/one' });
    expect(result.current.scopeSettings.language).toBe('german');
    expect(result.current.settings.language).toBe('german');
    expect(client.getQueryData<Snapshot>(queryKey('project', '/one'))?.settings.language).toBe('spanish');
    expect(client.getQueryData<Snapshot>(queryKey('global', '/one'))?.settings.language).toBe('turkish');
    expect(mockSend.mock.calls.some(([type, payload]) => type === MessageType.GET_CLAUDE_SETTINGS && payload.workingDir === '/two')).toBe(false);
  });

  it('does not apply an old-directory save broadcast after navigating to another project', async () => {
    layers['/one'].project.language = 'spanish';
    const { result, rerender, client } = setup();
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });
    await waitFor(() => expect(saves).toHaveLength(1));
    workingDirectory = '/two';
    rerender();
    await waitFor(() => expect(result.current.settings.language).toBe('german'));

    await act(async () => {
      changedHandler!({ payload: { settings: { language: 'spanish' }, overrides: ['language'] } });
    });
    expect(client.getQueryData<Snapshot>(queryKey('merged', '/two'))?.settings.language).toBe('german');
    expect(result.current.settings.language).toBe('german');
    await finish(0);
    await saved;
  });

  it('ignores a GET snapshot that arrives after a newer save has been confirmed', async () => {
    const { result, rerender, client } = setup();
    let saved!: Promise<void>;
    act(() => { saved = result.current.updateSetting('language', 'turkish'); });
    await waitFor(() => expect(saves).toHaveLength(1));

    const oldSnapshot = response('merged');
    const defaultSend = mockSend.getMockImplementation()!;
    let finishGet: ((snapshot: Snapshot) => void) | undefined;
    mockSend.mockImplementation((type: string, payload: Save['payload']) => {
      if (type === MessageType.GET_CLAUDE_SETTINGS && payload.workingDir === '/one' && !payload.scope && !finishGet) {
        return new Promise<Snapshot>(resolve => { finishGet = resolve; });
      }
      return defaultSend(type, payload);
    });
    let refetched!: Promise<void>;
    act(() => {
      refetched = client.refetchQueries({ queryKey: queryKey('merged'), exact: true });
    });
    await waitFor(() => expect(finishGet).toBeDefined());

    // Leaving the directory makes this GET inactive. The save's final active-only
    // invalidation will not cancel/refetch it, so Query alone cannot hide this race.
    workingDirectory = '/two';
    rerender();
    await waitFor(() => expect(result.current.settings.language).toBe('german'));
    await finish(0);
    await saved;
    expect(client.getQueryState(queryKey('merged'))?.fetchStatus).toBe('fetching');
    expect(client.getQueryData<Snapshot>(queryKey('merged'))?.settings.language).toBe('turkish');

    await act(async () => {
      finishGet!(oldSnapshot);
      await refetched;
    });
    expect(client.getQueryData<Snapshot>(queryKey('merged'))?.settings.language).toBe('turkish');
    expect(result.current.settings.language).toBe('german');
    workingDirectory = '/one';
    rerender();
    await waitFor(() => expect(result.current.settings.language).toBe('turkish'));
  });

  it.each(['scope', 'directory'] as const)('flushes a response-language draft to its captured writer when the %s changes before 400 ms', async transition => {
    layers['/one'].project.language = 'spanish';
    const client = seededClient();
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={client}>
        <ClaudeSettingsProvider>{children}</ClaudeSettingsProvider>
      </QueryClientProvider>
    );
    const view = render(<LanguageSettingsProbe />, { wrapper });
    if (transition === 'directory') {
      fireEvent.click(screen.getByRole('button', { name: 'Project scope' }));
    }
    const input = () => screen.getByRole('textbox', { name: 'Response language' });
    await waitFor(() => expect(input()).toHaveValue(transition === 'scope' ? 'english' : 'spanish'));
    vi.useFakeTimers();

    fireEvent.change(input(), { target: { value: 'turkish' } });
    expect(input()).toHaveValue('turkish');
    await act(async () => { await vi.advanceTimersByTimeAsync(250); });
    expect(saves).toHaveLength(0);

    await act(async () => {
      if (transition === 'scope') {
        fireEvent.click(screen.getByRole('button', { name: 'Project scope' }));
      } else {
        workingDirectory = '/two';
        view.rerender(<LanguageSettingsProbe />);
      }
    });
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(saves).toHaveLength(1);
    expect(saves[0].payload).toEqual({
      key: 'language', value: 'turkish', scope: transition === 'scope' ? 'global' : 'project', workingDir: '/one',
    });
    expect(input()).toHaveValue(transition === 'scope' ? 'spanish' : 'german');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();

    // The old timer was flushed and cleared; it must not write into the new
    // context at 400 ms or show the old save's feedback beside the new field.
    await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
    expect(saves).toHaveLength(1);
    await finish(0);
    await act(async () => { await vi.advanceTimersByTimeAsync(0); });
    expect(input()).toHaveValue(transition === 'scope' ? 'spanish' : 'german');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    expect(client.getQueryData<Snapshot>(queryKey(transition === 'scope' ? 'global' : 'project'))?.settings.language).toBe('turkish');
  });

  it('preserves each API error contract without editing caches while disconnected', async () => {
    const { result, rerender } = setup();
    connected = false;
    rerender();
    await expect(result.current.updateSetting('language', 'turkish')).rejects.toThrow('Bridge not connected');
    await expect(result.current.updateSettingWithScope('language', 'turkish', 'global')).resolves.toBeUndefined();
    await expect(result.current.updateSettingWithScope('language', 'turkish', 'global', { throwOnError: true })).rejects.toThrow('Bridge not connected');
    expect(result.current.scopeSettings.language).toBe('english');
    expect(saves).toHaveLength(0);
  });
});
