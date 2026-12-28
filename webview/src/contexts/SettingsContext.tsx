import { createContext, useContext, useState, useEffect, useLayoutEffect, useCallback, type ReactNode } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { SettingsState, DEFAULT_SETTINGS, SettingKey, ThemeMode } from '@/types/settings';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDir } from '@/contexts/WorkingDirContext';
import { isMobile } from '@/config/environment';
import { applyZoom, MOBILE_BASE_ZOOM, ZOOM_DEFAULT } from '@/utils/zoom';
import { isMessageColor, messageColorChannels } from '@/utils/messageColors';
import { MessageType, isSameWorkingDir } from '@/shared';
import { isGlobalOnlySetting, isShadowedByProject } from '@/utils/settingsScope';
import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { paletteTokens, readPalette, themeBase } from '@/theme/customTheme';
import { sceneThemeOf, sceneTokens } from '@/theme/sceneThemes';
import { applyDensity } from '@/utils/density';
import { checked } from '@/utils/checked';

interface SettingsContextValue {
  chatWithoutFolder: boolean;
  projectError?: string;
  /** The folder of the chats without a project (the Chat side of the rail), once the core has said. */
  chatDir: string | null;
  settings: SettingsState;
  /** One scope's own values; loaded only while {@link useLoadScopeSettings} is mounted. */
  scopeSettings: Partial<SettingsState>;
  /** Keep {@link scopeSettings} loaded until the returned function is called. */
  loadScopeSettings: () => () => void;
  isLoading: boolean;
  overrides: string[];
  scope: 'global' | 'project';
  setScope: (scope: 'global' | 'project') => void;
  updateSetting: <K extends keyof SettingsState>(key: K, value: SettingsState[K]) => Promise<void>;
  updateSettingWithScope: <K extends keyof SettingsState>(key: K, value: SettingsState[K], targetScope: 'global' | 'project', options?: { throwOnError?: boolean }) => Promise<void>;
  resetToGlobal: <K extends keyof SettingsState>(key: K, options?: { throwOnError?: boolean }) => Promise<void>;
  refreshSettings: () => Promise<void>;
  /** A corrupt global settings file (`~/.ai-bridge/settings.js`) as the backend
   *  last read it, or null when it reads fine. The backend runs on defaults and
   *  refuses to overwrite the file, so the UI raises this before the user's
   *  first save fails. */
  settingsFileProblem: SettingsFileProblem | null;
}

/** A global settings file that exists but cannot be read or parsed. */
export interface SettingsFileProblem {
  /** Absolute path of the file the user has to fix. */
  filePath: string;
  /** Short reason (a read or parse error message, never the file's content). */
  reason: string;
}

interface SettingsResponse {
  chatWithoutFolder?: boolean;
  projectError?: string;
  chatDir?: string;
  status?: string;
  settings?: SettingsState;
  overrides?: string[];
  error?: string;
}

const SettingsContext = createContext<SettingsContextValue | null>(null);

const STORAGE_KEY = 'ai-bridge-settings';

/** Read settings from localStorage. Used as react-query placeholderData so the
 * UI paints last-known settings instantly (no flash) while the bridge load runs. */
function readLocalStorageSettings(): SettingsState | undefined {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored) return { ...DEFAULT_SETTINGS, ...JSON.parse(stored) };
  } catch {
    console.warn('Failed to load settings from localStorage');
  }
  return undefined;
}

function writeLocalStorageSettings(settings: SettingsState): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
  } catch {
    /* ignore localStorage write error */
  }
}

interface SettingsProviderProps {
  children: ReactNode;
}

export function SettingsProvider({ children }: SettingsProviderProps) {
  const { isConnected, send, subscribe } = useBridgeContext();
  const { workingDirectory } = useWorkingDir();
  const queryClient = useQueryClient();
  const [scope, setScope] = useState<'global' | 'project'>('global');
  const [settingsFileProblem, setSettingsFileProblem] = useState<SettingsFileProblem | null>(null);
  // Only the settings page shows one scope's own values; the rest of the app
  // reads the merged view, so a chat tab never fetches them.
  const [scopeReaders, setScopeReaders] = useState(0);
  const loadScopeSettings = useCallback(() => {
    setScopeReaders((count) => count + 1);
    return () => setScopeReaders((count) => count - 1);
  }, []);

  const mergedQuery = useQuery<SettingsResponse>({
    queryKey: [MessageType.GET_SETTINGS, 'merged', workingDirectory],
    queryFn: async () => {
      const response = await send<SettingsResponse>(MessageType.GET_SETTINGS, { workingDir: workingDirectory });
      if (response?.settings && response.status !== 'error') writeLocalStorageSettings(response.settings);
      return response;
    },
    enabled: isConnected,
    // localStorage as instant placeholder (prevents flash before bridge load).
    placeholderData: () => {
      const ls = readLocalStorageSettings();
      return ls ? { settings: ls } : undefined;
    },
  });

  const scopeQuery = useQuery<SettingsResponse>({
    queryKey: [MessageType.GET_SETTINGS, scope, workingDirectory],
    queryFn: () => send<SettingsResponse>(MessageType.GET_SETTINGS, { workingDir: workingDirectory, scope }),
    enabled: isConnected && scopeReaders > 0,
  });

  // The folder of the chats without a project is one folder for the whole install, whichever
  // folder a read was about. So the last answer stands while the next folder's settings load, and
  // a window knows it stands in that folder before they answer: for that moment the placeholder
  // carries neither field, and the rail would take the chat folder for a project.
  const answeredChatDir = mergedQuery.data?.chatDir || null;
  const [lastChatDir, setLastChatDir] = useState<string | null>(null);
  if (answeredChatDir && answeredChatDir !== lastChatDir) setLastChatDir(answeredChatDir);
  const chatDir = answeredChatDir ?? lastChatDir;
  const chatWithoutFolder = mergedQuery.data?.chatWithoutFolder === true
    || (!!chatDir && !!workingDirectory && isSameWorkingDir(workingDirectory, chatDir));

  const settings = mergedQuery.data?.settings ?? DEFAULT_SETTINGS;
  const overrides = mergedQuery.data?.overrides ?? [];
  const scopeSettings = scopeQuery.data?.settings ?? {};
  const isLoading = mergedQuery.isLoading && !mergedQuery.data;
  const uiDensity = settings[SettingKey.UI_DENSITY];
  useLayoutEffect(() => applyDensity(uiDensity), [uiDensity]);

  // Apply font size to root element so rem-based sizes scale globally
  useEffect(() => {
    const fontSize = settings[SettingKey.FONT_SIZE];
    if (typeof fontSize === 'number' && Number.isFinite(fontSize)) {
      document.documentElement.style.fontSize = `${fontSize}px`;
    }
  }, [settings]);

  // Apply the UI zoom level (CmdOrCtrl +/- and CmdOrCtrl + wheel). This scales
  // the whole interface, unlike FONT_SIZE above which only scales rem-based
  // text — the two compose, so effective text size is fontSize × zoomLevel.
  // On phones the mobile base zoom is folded in so a user gesture adjusts
  // relative to the phone scale instead of collapsing back to the desktop one.
  useEffect(() => {
    const zoomLevel = settings[SettingKey.ZOOM_LEVEL];
    if (typeof zoomLevel === 'number' && Number.isFinite(zoomLevel)) {
      applyZoom(zoomLevel, isMobile() ? MOBILE_BASE_ZOOM : ZOOM_DEFAULT);
    }
  }, [settings]);

  // Apply chat message line spacing as a CSS variable consumed by streaming.css
  // (`.streaming-message`, streamdown paragraphs/list-items). The `--chat-line-height`
  // fallback in CSS keeps the previous look when the value is unset/invalid.
  useEffect(() => {
    const lineHeight = settings[SettingKey.LINE_HEIGHT];
    if (typeof lineHeight === 'number' && Number.isFinite(lineHeight)) {
      document.documentElement.style.setProperty('--chat-line-height', String(lineHeight));
    }
  }, [settings]);

  // Fold long lines in the monospace blocks (diffs, tool input/output) instead
  // of scrolling them sideways. Carried as a class on <html> rather than read by
  // each renderer: the blocks live in a dozen components, and a class costs one
  // CSS rule instead of a subscription and a prop in every one of them.
  useEffect(() => {
    document.documentElement.classList.toggle(
      'soft-wrap',
      settings[SettingKey.SOFT_WRAP] === true,
    );
  }, [settings]);

  // Low resource mode (off unless turned on) as a class on <html>, for the same
  // reason: it steps every infinite pulse (index.css), and those pulses live in
  // tool rows, workflow rows and the session header.
  useEffect(() => {
    document.documentElement.classList.toggle(
      'low-resource',
      settings[SettingKey.LOW_RESOURCE_MODE] === true,
    );
  }, [settings]);

  // The user's bubble tint and the navigator dots, as channel variables on <html>
  // so CSS applies its own alpha. Unset (or malformed) removes the variable and
  // the CSS fallback follows the theme accent — see workbench.css.
  useEffect(() => {
    const root = document.documentElement.style;
    const apply = (property: string, value: unknown) => {
      if (isMessageColor(value)) root.setProperty(property, messageColorChannels(value));
      else root.removeProperty(property);
    };
    apply('--user-message-rgb', settings[SettingKey.USER_MESSAGE_COLOR]);
    apply('--message-nav-rgb', settings[SettingKey.MESSAGE_NAVIGATOR_COLOR]);
  }, [settings]);

  // The Ledger view: `html.ledger` switches every window to the redesigned interface
  // (styles/ledger/). Before paint, so a window opens in the interface it will stay in.
  const ledgerView = settings[SettingKey.LEDGER_VIEW] === true;
  useLayoutEffect(() => {
    document.documentElement.classList.toggle('ledger', ledgerView);
  }, [ledgerView]);

  const theme = settings[SettingKey.THEME];
  const palette = settings[SettingKey.CUSTOM_THEME];
  const base = themeBase(theme, palette);
  const scene = settings[SettingKey.SCENE_THEME]?.id;
  useLayoutEffect(() => {
    if (theme !== ThemeMode.CUSTOM && theme !== ThemeMode.SCENE) return;
    const { style } = document.documentElement;
    const tokens = theme === ThemeMode.SCENE ? sceneTokens(sceneThemeOf({ id: scene })) : paletteTokens(readPalette(palette));
    for (const [name, color] of Object.entries(tokens)) style.setProperty(name, color);
    return () => { for (const name of Object.keys(tokens)) style.removeProperty(name); };
  }, [theme, palette, scene]);

  // Apply theme to <html> element. Toggles `.dark` class based on theme setting.
  // - LIGHT: explicit light, no `.dark` class
  // - DARK: explicit dark, `.dark` class on
  // - SYSTEM: follow the operating system (prefers-color-scheme).
  useEffect(() => {
    document.documentElement.classList.toggle('modern-technical', theme === ThemeMode.MODERN_TECHNICAL);
    document.documentElement.style.backgroundColor = 'var(--surface-base)';
    const applyDark = () => document.documentElement.classList.add('dark');
    const applyLight = () => document.documentElement.classList.remove('dark');

    if (base === ThemeMode.DARK) {
      applyDark();
      return;
    }
    if (base === ThemeMode.LIGHT) {
      applyLight();
      return;
    }

    // SYSTEM mode: detect prefers-color-scheme and subscribe to changes
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    if (mq.matches) applyDark(); else applyLight();
    const handler = (e: MediaQueryListEvent) => (e.matches ? applyDark() : applyLight());
    mq.addEventListener('change', handler);
    return () => mq.removeEventListener('change', handler);
  }, [theme, base]);

  // The backend reports the global settings file's read state with every
  // GET_SETTINGS answer: raise the warning at load (instead of at the first
  // failed save), and withdraw it once the file reads again.
  useEffect(() => {
    if (!isConnected) return;
    const unsubscribe = subscribe(MessageType.SETTINGS_FILE_STATUS, (message) => {
      const payload = message.payload as { unreadable?: unknown; filePath?: unknown; reason?: unknown } | undefined;
      if (typeof payload?.unreadable !== 'boolean') return;
      if (!payload.unreadable) {
        setSettingsFileProblem(null);
        return;
      }
      if (typeof payload.filePath === 'string' && typeof payload.reason === 'string') {
        setSettingsFileProblem({ filePath: payload.filePath, reason: payload.reason });
      }
    });
    return unsubscribe;
  }, [isConnected, subscribe]);

  // External changes pushed by the backend: patch the merged cache and
  // invalidate every GET_SETTINGS variant so scope reads re-sync.
  useEffect(() => {
    if (!isConnected) return;
    const unsubscribe = subscribe(MessageType.SETTINGS_CHANGED, (message) => {
      const payload = message.payload as Record<string, unknown>;
      const newSettings = payload?.settings as SettingsState | undefined;
      const newOverrides = payload?.overrides as string[] | undefined;
      const matchesProject = Object.prototype.hasOwnProperty.call(payload ?? {}, 'workingDir') && (payload.workingDir ?? null) === (workingDirectory ?? null);
      if (!matchesProject || !newSettings) {
        // A merged snapshot from another project cannot describe this view.
        // Legacy/global pushes without an identity also require our own read.
        void queryClient.invalidateQueries({ queryKey: [MessageType.GET_SETTINGS] });
        return;
      }
      if (newSettings) {
        writeLocalStorageSettings(newSettings);
        queryClient.setQueryData<SettingsResponse>(
          [MessageType.GET_SETTINGS, 'merged', workingDirectory],
          (old) => ({ ...old, settings: newSettings, ...(newOverrides ? { overrides: newOverrides } : {}) }),
        );
      }
      // Mark scope variants stale without an immediate refetch — they re-sync on
      // next access, so an external change never triggers a redundant GET.
      queryClient.invalidateQueries({ queryKey: [MessageType.GET_SETTINGS], refetchType: 'none' });
    });
    return unsubscribe;
  }, [isConnected, subscribe, queryClient, workingDirectory]);

  // Optimistically patch the UI, but persist only confirmed server snapshots.
  // A disconnected or failed save restores the previous value and reports why.
  //
  // The merged cache is what the whole app renders from, so writing into it claims
  // the effective value changed. That claim is only true when the scope being
  // written to is the one that wins. Saving globally while the project overrides
  // the same key changes nothing the user can see — and showing it anyway is what
  // made a global change look applied until the next reload (issue #344).
  //
  // `overrides` rides along with the merged settings and names exactly which keys
  // the project has taken over, so the check needs no extra state: it reads the
  // cache entry that is already there.
  const applyOptimistic = useCallback(
    <K extends keyof SettingsState>(key: K, value: SettingsState[K], targetScope: 'global' | 'project'): { mergedKey: unknown[]; previous: SettingsResponse | undefined; next: SettingsState } => {
      const mergedKey = [MessageType.GET_SETTINGS, 'merged', workingDirectory];
      const previous = queryClient.getQueryData<SettingsResponse>(mergedKey);
      const shadowedByProject = isShadowedByProject(key as string, targetScope, previous?.overrides);
      // A shadowed save leaves the effective value alone, so `next` keeps the
      // current one. Only a subsequent confirmed backend snapshot is mirrored
      // into localStorage; optimistic values never become startup defaults.
      const base = previous?.settings ?? DEFAULT_SETTINGS;
      const next = shadowedByProject ? { ...base } : { ...base, [key]: value };
      if (!shadowedByProject) {
        queryClient.setQueryData<SettingsResponse>(mergedKey, (old) => ({ ...old, settings: next }));
      }
      return { mergedKey, previous, next };
    },
    [queryClient, workingDirectory],
  );

  const updateSettingWithScope = useCallback(
    async <K extends keyof SettingsState>(key: K, value: SettingsState[K], requestedScope: 'global' | 'project', options?: { throwOnError?: boolean }) => {
      // A setting that names a program to run is global only, whichever tab the
      // page is on (see GLOBAL_ONLY_SETTING_KEYS).
      const targetScope = isGlobalOnlySetting(key as string) ? 'global' : requestedScope;
      const { mergedKey, previous, next } = applyOptimistic(key, value, targetScope);
      try {
        if (!isConnected) throw new Error('Not connected');
        const response = await send<SettingsResponse>(MessageType.SAVE_SETTINGS, { key, value, scope: targetScope, workingDir: workingDirectory });
        checked(response, 'saveFailed');
        // SETTINGS_CHANGED, sent before this ACK, already put the merged view in
        // the cache. Only the scope that was written needs reading again.
        await queryClient.invalidateQueries({ queryKey: [MessageType.GET_SETTINGS, targetScope, workingDirectory], exact: true });
      } catch (error) {
        // Roll back only this value, without undoing other concurrent saves.
        queryClient.setQueryData<SettingsResponse>(mergedKey, current => {
          if (current?.settings?.[key] !== next[key]) return current;
          return { ...current, settings: { ...current.settings, [key]: previous?.settings ? previous.settings[key] : DEFAULT_SETTINGS[key] } };
        });
        console.warn('Failed to save setting:', error);
        if (options?.throwOnError) throw error;
        toast.error(i18n.t('aibridge:errors.saveSettings'));
      }
    },
    [applyOptimistic, isConnected, send, workingDirectory, queryClient],
  );

  const updateSetting = useCallback(
    <K extends keyof SettingsState>(key: K, value: SettingsState[K]) =>
      updateSettingWithScope(key, value, scope),
    [scope, updateSettingWithScope],
  );

  const resetToGlobal = useCallback(async <K extends keyof SettingsState>(key: K, options?: { throwOnError?: boolean }) => {
    if (!isConnected || !workingDirectory) {
      if (options?.throwOnError) throw new Error('Settings connection unavailable');
      return;
    }
    try {
      const response = await send<SettingsResponse>(MessageType.SAVE_SETTINGS, { key, value: null, scope: 'project', workingDir: workingDirectory });
      checked(response, 'saveFailed');
      // The merged view arrived with SETTINGS_CHANGED; re-read the project layer.
      void queryClient.invalidateQueries({ queryKey: [MessageType.GET_SETTINGS, 'project', workingDirectory], exact: true });
    } catch (error) {
      console.warn('Failed to reset setting to global:', error);
      toast.error(i18n.t('aibridge:errors.saveSettings'));
      if (options?.throwOnError) throw error;
    }
  }, [isConnected, send, workingDirectory, queryClient]);

  const refreshSettings = useCallback(async () => {
    await queryClient.invalidateQueries({ queryKey: [MessageType.GET_SETTINGS] });
  }, [queryClient]);

  return (
    <SettingsContext.Provider value={{
      chatWithoutFolder,
      projectError: mergedQuery.data?.projectError,
      chatDir,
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
      settingsFileProblem,
    }}>
      {children}
    </SettingsContext.Provider>
  );
}

export function useSettings(): SettingsContextValue {
  const context = useContext(SettingsContext);
  if (!context) {
    throw new Error('useSettings must be used within a SettingsProvider');
  }
  return context;
}

/** Load the selected scope's own settings while the caller is mounted (the settings page). */
export function useLoadScopeSettings(): void {
  const { loadScopeSettings } = useSettings();
  useEffect(() => loadScopeSettings(), [loadScopeSettings]);
}

/**
 * Settings when a provider is mounted, null otherwise.
 *
 * For consumers that only read a setting to refine behaviour and have a sane
 * answer without one — the mirror of [useWorkingDirOrNull]. Anything that
 * cannot function without settings should keep using [useSettings] and fail
 * loudly instead.
 */
export function useSettingsOrNull(): SettingsContextValue | null {
  return useContext(SettingsContext);
}

export { SettingsContext };
