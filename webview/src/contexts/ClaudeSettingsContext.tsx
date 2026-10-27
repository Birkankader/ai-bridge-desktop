import { createContext, useContext, useState, useEffect, useCallback, useRef, type ReactNode } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ClaudeSettingsState, DEFAULT_CLAUDE_SETTINGS } from '@/types/claude-settings';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { MessageType } from '@/shared';

interface ClaudeSettingsContextValue {
  settings: ClaudeSettingsState;
  /** One scope's own values; loaded only while {@link useLoadScopeClaudeSettings} is mounted. */
  scopeSettings: Partial<ClaudeSettingsState>;
  /** Keep {@link scopeSettings} loaded until the returned function is called. */
  loadScopeSettings: () => () => void;
  isLoading: boolean;
  overrides: string[];
  scope: 'global' | 'project';
  setScope: (scope: 'global' | 'project') => void;
  updateSetting: <K extends keyof ClaudeSettingsState>(key: K, value: ClaudeSettingsState[K]) => Promise<void>;
  updateSettingWithScope: <K extends keyof ClaudeSettingsState>(key: K, value: ClaudeSettingsState[K], targetScope: 'global' | 'project', options?: { throwOnError?: boolean }) => Promise<void>;
  resetToGlobal: <K extends keyof ClaudeSettingsState>(key: K) => Promise<void>;
  refreshSettings: () => Promise<void>;
}

interface ClaudeSettingsResponse {
  status?: string;
  settings?: ClaudeSettingsState;
  overrides?: string[];
  error?: string;
}

type SettingsScope = 'global' | 'project';
type SettingsView = SettingsScope | 'merged';
interface SettingField { present: boolean; value?: unknown }
type SettingLayers = Record<SettingsScope, SettingField>;
interface PendingWrite {
  scope: SettingsScope;
  value: unknown;
  persist: () => Promise<void>;
  resolve: () => void;
  reject: (error: unknown) => void;
}
interface SettingWrites {
  key: string;
  workingDir: string | null;
  base?: SettingLayers;
  pending: PendingWrite[];
}

function readField(settings: Partial<ClaudeSettingsState> | undefined, key: string): SettingField {
  return { present: !!settings && Object.prototype.hasOwnProperty.call(settings, key), value: settings?.[key] };
}

// Match Claude's object inheritance: objects merge recursively, arrays replace.
function inheritValue(global: unknown, project: unknown): unknown {
  if (!global || !project || typeof global !== 'object' || typeof project !== 'object'
    || Array.isArray(global) || Array.isArray(project)) return project;
  const inherited = { ...global } as Record<string, unknown>;
  for (const [key, value] of Object.entries(project)) {
    if (['__proto__', 'constructor', 'prototype'].includes(key)) continue;
    inherited[key] = inheritValue(inherited[key], value);
  }
  return inherited;
}

function projectWrites(group: SettingWrites): SettingLayers | undefined {
  if (!group.base) return undefined;
  const layers = { ...group.base };
  for (const write of group.pending) {
    // The SAVE protocol removes the key for null/undefined; neither is a raw override.
    layers[write.scope] = { present: write.value != null, value: write.value };
  }
  return layers;
}

function patchField(response: ClaudeSettingsResponse | undefined, key: string, layers: SettingLayers, view: SettingsView): ClaudeSettingsResponse {
  const field = view === 'merged'
    ? layers.project.present
      ? { present: true, value: inheritValue(layers.global.value, layers.project.value) }
      : layers.global
    : layers[view];
  const settings = { ...response?.settings } as ClaudeSettingsState;
  if (field.present) settings[key] = field.value;
  else delete settings[key];
  const next = { ...response, settings };
  if (view === 'merged') {
    const overrides = (response?.overrides ?? []).filter(name => name !== key);
    if (layers.project.present) overrides.push(key);
    next.overrides = overrides;
  }
  return next;
}

const ClaudeSettingsContext = createContext<ClaudeSettingsContextValue | null>(null);

interface ClaudeSettingsProviderProps {
  children: ReactNode;
}

export function ClaudeSettingsProvider({ children }: ClaudeSettingsProviderProps) {
  const { isConnected, send, subscribe } = useBridgeContext();
  // Absent in tests that mock the context: load as before.
  const { workingDirectory, loadsChatData = true } = useWorkingDir();
  const queryClient = useQueryClient();
  const [scope, setScope] = useState<'global' | 'project'>('global');
  // Only the settings page shows one scope's own values; the rest of the app
  // reads the merged view, so a chat tab never fetches them.
  const [scopeReaders, setScopeReaders] = useState(0);
  const loadScopeSettings = useCallback(() => {
    setScopeReaders((count) => count + 1);
    return () => setScopeReaders((count) => count - 1);
  }, []);
  // Scopes share an effective value, so serialize both scopes for one directory/key.
  // Other fields can save independently without a failed write rolling them back.
  const writes = useRef(new Map<string, SettingWrites>());
  const revisions = useRef(new Map<string | null, number>());

  const preservePending = useCallback((response: ClaudeSettingsResponse, view: SettingsView, workingDir: string | null) => {
    let next = response;
    for (const group of writes.current.values()) {
      const layers = projectWrites(group);
      if (group.workingDir === workingDir && layers) next = patchField(next, group.key, layers, view);
    }
    return next;
  }, []);

  const readSettings = useCallback(async (view: SettingsView, workingDir: string | null) => {
    const revision = revisions.current.get(workingDir) ?? 0;
    const response = await send<ClaudeSettingsResponse>(MessageType.GET_CLAUDE_SETTINGS, {
      workingDir, ...(view === 'merged' ? {} : { scope: view }),
    });
    // A scope-switch GET can finish after the save that superseded its snapshot.
    if (revision !== (revisions.current.get(workingDir) ?? 0)) {
      const current = queryClient.getQueryData<ClaudeSettingsResponse>([MessageType.GET_CLAUDE_SETTINGS, view, workingDir]);
      if (current) return current;
    }
    return preservePending(response, view, workingDir);
  }, [send, queryClient, preservePending]);

  // queryKey base is the message type itself (see CLAUDE.md consistent-naming).
  // 'merged' is the effective settings the app consumes; the scope variant is the
  // raw per-scope values the settings page edits.
  const mergedKey = [MessageType.GET_CLAUDE_SETTINGS, 'merged', workingDirectory] as const;
  const scopeKey = [MessageType.GET_CLAUDE_SETTINGS, scope, workingDirectory] as const;

  const mergedQuery = useQuery<ClaudeSettingsResponse>({
    queryKey: mergedKey,
    queryFn: () => readSettings('merged', workingDirectory),
    enabled: isConnected && loadsChatData,
  });

  const scopeQuery = useQuery<ClaudeSettingsResponse>({
    queryKey: scopeKey,
    queryFn: () => readSettings(scope, workingDirectory),
    enabled: isConnected && scopeReaders > 0,
  });

  const settings = mergedQuery.data?.settings ?? DEFAULT_CLAUDE_SETTINGS;
  const overrides = mergedQuery.data?.overrides ?? [];
  const scopeSettings = scopeQuery.data?.settings ?? {};
  const isLoading = mergedQuery.isLoading;

  // External changes pushed by the backend: patch the merged cache in place and
  // invalidate every GET_CLAUDE_SETTINGS variant so scope reads re-sync.
  useEffect(() => {
    if (!isConnected) return;
    const unsubscribe = subscribe(MessageType.CLAUDE_SETTINGS_CHANGED, (message) => {
      const payload = message.payload as Record<string, unknown>;
      const newSettings = payload?.settings as ClaudeSettingsState | undefined;
      const newOverrides = payload?.overrides as string[] | undefined;
      // Saves broadcast before their ACK, but the legacy push carries no directory.
      // If navigation left a save behind, its merged values cannot be applied to
      // the new directory; fetch that directory's own effective settings instead.
      const otherDirectorySaving = [...writes.current.values()].some(group => group.workingDir !== workingDirectory);
      if (newSettings && !otherDirectorySaving) {
        queryClient.setQueryData<ClaudeSettingsResponse>(
          [MessageType.GET_CLAUDE_SETTINGS, 'merged', workingDirectory],
          (old) => preservePending({ ...old, settings: newSettings, ...(newOverrides ? { overrides: newOverrides } : {}) }, 'merged', workingDirectory),
        );
      } else if (newSettings) {
        void queryClient.invalidateQueries({
          queryKey: [MessageType.GET_CLAUDE_SETTINGS, 'merged', workingDirectory], exact: true,
        });
      }
      // Mark scope variants stale without an immediate refetch — they re-sync on
      // next access, so an external change never triggers a redundant GET.
      queryClient.invalidateQueries({ queryKey: [MessageType.GET_CLAUDE_SETTINGS], refetchType: 'none' });
    });
    return unsubscribe;
  }, [isConnected, subscribe, queryClient, workingDirectory, preservePending]);

  const saveSetting = useCallback(
    (key: string, value: unknown, targetScope: SettingsScope): Promise<void> => {
      if (!isConnected) return Promise.reject(new Error('Bridge not connected'));
      const workingDir = workingDirectory;
      revisions.current.set(workingDir, (revisions.current.get(workingDir) ?? 0) + 1);
      const id = JSON.stringify([workingDir, key]);
      const existing = writes.current.get(id);
      const group: SettingWrites = existing ?? { key, workingDir, pending: [] };
      writes.current.set(id, group);

      const paint = () => {
        const layers = projectWrites(group);
        if (!layers) return;
        for (const view of ['global', 'project', 'merged'] as const) {
          queryClient.setQueryData<ClaudeSettingsResponse>(
            [MessageType.GET_CLAUDE_SETTINGS, view, workingDir],
            old => patchField(old, key, layers, view),
          );
        }
      };

      const result = new Promise<void>((resolve, reject) => {
        group.pending.push({
          scope: targetScope, value, resolve, reject,
          persist: async () => {
            const response = await send<ClaudeSettingsResponse>(MessageType.SAVE_CLAUDE_SETTINGS, {
              key, value, scope: targetScope, workingDir,
            });
            if (response?.status === 'error') throw new Error(response.error || 'Save failed');
          },
        });
      });
      paint();
      if (existing) return result;

      void (async () => {
        const cacheKey = (view: SettingsView) => [MessageType.GET_CLAUDE_SETTINGS, view, workingDir];
        try {
          // Prevent an older GET from overwriting the optimistic value. A query
          // started later (e.g. by changing scope) also reapplies pending writes.
          await Promise.all((['merged', 'global', 'project'] as const).map(view =>
            queryClient.cancelQueries({ queryKey: cacheKey(view), exact: true }),
          ));
          const readScope = async (view: SettingsScope) => {
            const cached = queryClient.getQueryData<ClaudeSettingsResponse>(cacheKey(view));
            if (cached && !queryClient.getQueryState(cacheKey(view))?.isInvalidated) return cached;
            const response = await send<ClaudeSettingsResponse>(MessageType.GET_CLAUDE_SETTINGS, { workingDir, scope: view });
            if (response?.status === 'error') throw new Error(response.error || 'Settings could not be loaded');
            const next = preservePending(response, view, workingDir);
            queryClient.setQueryData(cacheKey(view), next);
            return next;
          };
          // Both raw layers are needed for inheritance and to avoid creating a
          // partial project cache that would hide its other fields on a scope switch.
          const global = await readScope('global');
          const project = workingDir ? await readScope('project') : undefined;
          group.base = { global: readField(global.settings, key), project: readField(project?.settings, key) };
          paint();

          while (group.pending.length) {
            const write = group.pending[0];
            try {
              await write.persist();
              group.base[write.scope] = { present: write.value != null, value: write.value };
              group.pending.shift();
              revisions.current.set(workingDir, (revisions.current.get(workingDir) ?? 0) + 1);
              paint();
              write.resolve();
            } catch (error) {
              group.pending.shift();
              revisions.current.set(workingDir, (revisions.current.get(workingDir) ?? 0) + 1);
              // Rebase later edits over the last successful value, not over a
              // failed optimistic snapshot. Only this field is patched.
              paint();
              write.reject(error);
            }
          }
        } catch (error) {
          for (const write of group.pending.splice(0)) write.reject(error);
        } finally {
          writes.current.delete(id);
          // A full GET while another field is saving could restore its old value.
          // Refresh only once this directory's writes have drained, and only the
          // captured directory: an ACK must not target a newly selected project.
          if (![...writes.current.values()].some(other => other.workingDir === workingDir)) {
            for (const view of ['merged', 'global', 'project'] as const) {
              void queryClient.invalidateQueries({ queryKey: cacheKey(view), exact: true });
            }
          }
        }
      })();
      return result;
    },
    [isConnected, workingDirectory, queryClient, send, preservePending],
  );

  const updateSetting = useCallback(
    async <K extends keyof ClaudeSettingsState>(key: K, value: ClaudeSettingsState[K]) => {
      try {
        await saveSetting(String(key), value, scope);
      } catch (error) {
        console.warn('[ClaudeSettingsContext] Failed to save setting:', error);
        throw error;
      }
    },
    [saveSetting, scope],
  );

  const updateSettingWithScope = useCallback(
    async <K extends keyof ClaudeSettingsState>(key: K, value: ClaudeSettingsState[K], targetScope: 'global' | 'project', options?: { throwOnError?: boolean }) => {
      try {
        await saveSetting(String(key), value, targetScope);
      } catch (error) {
        console.warn('[ClaudeSettingsContext] Failed to save setting with scope:', error);
        if (options?.throwOnError) throw error;
      }
    },
    [saveSetting],
  );

  // Remove a project override, reverting to the global value.
  const resetToGlobal = useCallback(async <K extends keyof ClaudeSettingsState>(key: K) => {
    if (!isConnected || !workingDirectory) return;
    try {
      await saveSetting(String(key), null, 'project');
    } catch (error) {
      console.warn('[ClaudeSettingsContext] Failed to reset setting to global:', error);
    }
  }, [isConnected, saveSetting, workingDirectory]);

  const refreshSettings = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: [MessageType.GET_CLAUDE_SETTINGS] });
  }, [queryClient]);

  return (
    <ClaudeSettingsContext.Provider value={{
      settings,
      scopeSettings,
      loadScopeSettings,
      isLoading,
      overrides,
      scope,
      setScope,
      updateSetting,
      updateSettingWithScope,
      resetToGlobal,
      refreshSettings,
    }}>
      {children}
    </ClaudeSettingsContext.Provider>
  );
}

export function useClaudeSettings(): ClaudeSettingsContextValue {
  const context = useContext(ClaudeSettingsContext);
  if (!context) {
    throw new Error('useClaudeSettings must be used within a ClaudeSettingsProvider');
  }
  return context;
}

/** Load the selected scope's own Claude settings while the caller is mounted (the settings page). */
export function useLoadScopeClaudeSettings(): void {
  const { loadScopeSettings } = useClaudeSettings();
  useEffect(() => loadScopeSettings(), [loadScopeSettings]);
}

/**
 * Claude settings when a provider is mounted, null otherwise.
 *
 * The mirror of [useSettingsOrNull], for consumers that only read a value to
 * refine presentation and have a sane answer without one. Anything that cannot
 * function without these settings should keep using [useClaudeSettings] and fail
 * loudly instead.
 */
export function useClaudeSettingsOrNull(): ClaudeSettingsContextValue | null {
  return useContext(ClaudeSettingsContext);
}

export { ClaudeSettingsContext };
