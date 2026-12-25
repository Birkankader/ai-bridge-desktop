import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useReducer,
  type ReactNode,
} from 'react';
import { useBridgeContext } from './BridgeContext';
import {
  MessageType,
  type AppUpdateChecked,
  type AppUpdateInfo,
  type AppUpdateProgress,
  type CheckForUpdateResult,
  type InstallBusyReason,
  type InstallUpdateRequest,
  type InstallUpdateResult,
} from '@/shared';
import { rememberUpdateNotes } from '@/components/WhatsNew/whatsNewStore';
import { useReportUserActivity } from '@/hooks/useReportUserActivity';

/**
 * Updating AI Bridge itself, as every window sees it: the newest version a check found, the user's
 * "not now" for that version, and how an install that was started is going. The host pushes
 * UPDATE_AVAILABLE and UPDATE_PROGRESS to every window, so a window that did not ask follows along.
 *
 * Nothing here downloads anything: that starts with {@link AppUpdateValue.installAndRestart}, which is
 * the click on "Install and restart", or in the core by itself once the app has been idle a while (the
 * setting `autoInstallUpdates`). For that the provider tells the core when the person uses this window
 * (`useReportUserActivity`); the progress of such an install arrives here like any other, and one that
 * gave way ends with `postponed`, which puts the banner back to its offer.
 */

/** Where an install is. `busy` and `failed` end it: the app did not restart. */
export type InstallPhase = 'idle' | 'starting' | 'downloading' | 'installing' | 'busy' | 'failed';

export interface InstallState {
  phase: InstallPhase;
  /** Bytes received so far, while downloading. */
  downloaded?: number;
  /** The size of the download, when the server said. */
  total?: number;
  /** Why it failed. */
  error?: string;
  /** With `phase: 'busy'`: the work that made it wait. */
  busyReason?: InstallBusyReason;
  /** With `busyReason: 'backgroundTasks'`: how many tasks are running. */
  backgroundTasks?: number;
}

/** How the last check ended, whoever asked for it: this window, another one, or the core by itself. */
export interface LastCheck {
  /** When, in milliseconds since 1970. */
  at: number;
  /** Why the feed could not be read; absent when it answered. */
  error?: string;
}

/** What {@link AppUpdateValue.checkNow} found. */
export type CheckOutcome =
  | { kind: 'available'; update: AppUpdateInfo }
  | { kind: 'up-to-date'; currentVersion: string }
  | { kind: 'not-configured' }
  | { kind: 'error'; error: string };

export interface AppUpdateValue {
  /** The newest update a check found (the start-up check or the user's own), if any. */
  available: AppUpdateInfo | null;
  /** How the last check ended; null while none was made since the app started. */
  lastCheck: LastCheck | null;
  /**
   * The version that is running, once the host has said (it does when the window asks what the
   * last check found). Null before that and in a build without an update feed.
   */
  currentVersion: string | null;
  /** The banner is shown: an update exists and the user did not dismiss that version. */
  bannerVisible: boolean;
  install: InstallState;
  /** Hide the banner for the version on offer, until the app is started again. */
  dismiss: () => void;
  /**
   * Download, install and restart (INSTALL_UPDATE). Refused while a reply is running, a CLI update, a
   * harness install or an MCP sign-in is, and while CLIs have background tasks running - unless
   * `allowBackgroundTasks` ("Install anyway"), which ends those.
   */
  installAndRestart: (options?: InstallUpdateRequest) => Promise<void>;
  /** Ask the feed now (CHECK_FOR_UPDATE). Never rejects. */
  checkNow: () => Promise<CheckOutcome>;
}

/** Remembered per window for the life of the window, so a reload keeps "not now" and a restart ends it. */
export const DISMISSED_VERSION_KEY = 'ai-bridge-update-dismissed-version';

function readDismissed(): string | null {
  try {
    return sessionStorage.getItem(DISMISSED_VERSION_KEY);
  } catch {
    return null;
  }
}

function writeDismissed(version: string) {
  try {
    sessionStorage.setItem(DISMISSED_VERSION_KEY, version);
  } catch {
    // Private mode or blocked storage: the dismissal then lasts as long as this page.
  }
}

interface State {
  available: AppUpdateInfo | null;
  lastCheck: LastCheck | null;
  currentVersion: string | null;
  dismissedVersion: string | null;
  install: InstallState;
}

type Action =
  | { type: 'announced'; update: AppUpdateInfo }
  | { type: 'version'; version: string }
  | { type: 'checked'; check: LastCheck }
  | { type: 'cleared' }
  | { type: 'dismissed'; version: string }
  | { type: 'install-started' }
  | { type: 'install-refused'; phase: 'failed'; error?: string }
  | { type: 'install-busy'; reason?: InstallBusyReason; count?: number }
  | { type: 'progress'; progress: AppUpdateProgress };

const IDLE: InstallState = { phase: 'idle' };

/** A stop for running work. A host that names no reason (an older one) was waiting for a reply. */
function busyState(reason: InstallBusyReason | undefined, count: number | undefined): InstallState {
  const busyReason = reason ?? 'reply';
  return busyReason === 'backgroundTasks'
    ? { phase: 'busy', busyReason, backgroundTasks: count }
    : { phase: 'busy', busyReason };
}

function reducer(state: State, action: Action): State {
  switch (action.type) {
    case 'announced':
      return { ...state, available: action.update, currentVersion: action.update.currentVersion || state.currentVersion };
    case 'version':
      return state.currentVersion === action.version ? state : { ...state, currentVersion: action.version };
    case 'checked':
      return { ...state, lastCheck: action.check };
    case 'cleared':
      return { ...state, available: null };
    case 'dismissed':
      return { ...state, dismissedVersion: action.version };
    case 'install-started':
      return { ...state, install: { phase: 'starting' } };
    case 'install-refused':
      return { ...state, install: { phase: action.phase, error: action.error } };
    case 'install-busy':
      return { ...state, install: busyState(action.reason, action.count) };
    case 'progress': {
      const { progress } = action;
      if (progress.phase === 'installing') return { ...state, install: { phase: 'installing' } };
      // An automatic install gave way: nobody asked for it, so there is nothing to say but the offer.
      if (progress.phase === 'postponed') return { ...state, install: IDLE };
      if (progress.phase === 'busy') return { ...state, install: busyState(progress.reason, progress.count) };
      if (progress.phase === 'failed') return { ...state, install: { phase: 'failed', error: progress.error } };
      if (typeof progress.downloaded !== 'number') return state;
      return {
        ...state,
        install: { phase: 'downloading', downloaded: progress.downloaded, total: progress.total },
      };
    }
  }
}

const AppUpdateContext = createContext<AppUpdateValue | null>(null);

/** The update an `available: true` answer describes. */
function infoOf(result: AppUpdateInfo): AppUpdateInfo {
  return { version: result.version, currentVersion: result.currentVersion, notes: result.notes, date: result.date };
}

/** The check a push or a cached answer tells of; null when it tells of none. */
function checkOf(told: Partial<AppUpdateChecked> | undefined): LastCheck | null {
  if (typeof told?.checkedAt !== 'number') return null;
  return told.checkError ? { at: told.checkedAt, error: told.checkError } : { at: told.checkedAt };
}

export function AppUpdateProvider({ children }: { children: ReactNode }) {
  const { send, sendRaw, subscribe, isConnected } = useBridgeContext();
  const [state, dispatch] = useReducer(reducer, undefined, (): State => ({
    available: null,
    lastCheck: null,
    currentVersion: null,
    dismissedVersion: readDismissed(),
    install: IDLE,
  }));

  useReportUserActivity(isConnected, sendRaw);

  useEffect(() => {
    const offAvailable = subscribe(MessageType.UPDATE_AVAILABLE, (message) => {
      const update = message.payload as AppUpdateInfo | undefined;
      if (update?.version) dispatch({ type: 'announced', update });
    });
    const offChecked = subscribe(MessageType.UPDATE_CHECKED, (message) => {
      const check = checkOf(message.payload as AppUpdateChecked | undefined);
      if (check) dispatch({ type: 'checked', check });
    });
    const offProgress = subscribe(MessageType.UPDATE_PROGRESS, (message) => {
      const progress = (message.payload ?? {}) as AppUpdateProgress;
      dispatch({ type: 'progress', progress });
    });
    const offWithdrawn = subscribe(MessageType.UPDATE_WITHDRAWN, () => {
      dispatch({ type: 'cleared' });
    });
    return () => {
      offWithdrawn();
      offAvailable();
      offChecked();
      offProgress();
    };
  }, [subscribe]);

  // The version an update starts knows nothing of the feed: keep its notes now, while this process
  // runs on, for that version to show at its first start. Kept for a version that is never installed
  // they are never shown (they belong to another version than the running one).
  useEffect(() => {
    if (state.available) rememberUpdateNotes(state.available, state.currentVersion);
  }, [state.available, state.currentVersion]);

  // The pushes went to the windows that were open when the check was made. A window that opens later,
  // or is reloaded, asks what is known (nothing is asked of the feed).
  useEffect(() => {
    if (!isConnected) return;
    let cancelled = false;
    void (async () => {
      try {
        const result = await send<CheckForUpdateResult>(MessageType.CHECK_FOR_UPDATE, { cached: true });
        if (cancelled || result?.status !== 'ok') return;
        const check = checkOf(result);
        if (check) dispatch({ type: 'checked', check });
        if (result.currentVersion) dispatch({ type: 'version', version: result.currentVersion });
        if (result.available !== true) return;
        dispatch({ type: 'announced', update: infoOf(result) });
      } catch {
        // Nothing known is the same as nothing to offer.
      }
    })();
    return () => { cancelled = true; };
  }, [isConnected, send]);

  const dismiss = useCallback(() => {
    const version = state.available?.version;
    if (!version) return;
    writeDismissed(version);
    dispatch({ type: 'dismissed', version });
  }, [state.available?.version]);

  const installAndRestart = useCallback(async (options?: InstallUpdateRequest) => {
    dispatch({ type: 'install-started' });
    try {
      // A plain install sends no payload; "Install anyway" says what it gives up.
      const result = options?.allowBackgroundTasks
        ? await send<InstallUpdateResult>(MessageType.INSTALL_UPDATE, { allowBackgroundTasks: true })
        : await send<InstallUpdateResult>(MessageType.INSTALL_UPDATE);
      if (result.status === 'busy') dispatch({ type: 'install-busy', reason: result.reason, count: result.count });
      else if (result.status === 'error') dispatch({ type: 'install-refused', phase: 'failed', error: result.error });
      // 'ok': the install runs; its progress arrives as UPDATE_PROGRESS.
    } catch (error) {
      dispatch({
        type: 'install-refused',
        phase: 'failed',
        error: error instanceof Error ? error.message : String(error),
      });
    }
  }, [send]);

  const checkNow = useCallback(async (): Promise<CheckOutcome> => {
    const failed = (error: string): CheckOutcome => {
      dispatch({ type: 'checked', check: { at: Date.now(), error } });
      return { kind: 'error', error };
    };
    try {
      const result = await send<CheckForUpdateResult>(MessageType.CHECK_FOR_UPDATE);
      if (result.status === 'disabled') return { kind: 'not-configured' };
      if (result.status === 'error') return failed(result.error);
      dispatch({ type: 'checked', check: { at: Date.now() } });
      if (result.available) {
        const update = infoOf(result);
        dispatch({ type: 'announced', update });
        return { kind: 'available', update };
      }
      // The host forgot the update it had announced, so this window does too.
      dispatch({ type: 'cleared' });
      if (result.currentVersion) dispatch({ type: 'version', version: result.currentVersion });
      return { kind: 'up-to-date', currentVersion: result.currentVersion };
    } catch (error) {
      return failed(error instanceof Error ? error.message : String(error));
    }
  }, [send]);

  const value = useMemo<AppUpdateValue>(() => ({
    available: state.available,
    lastCheck: state.lastCheck,
    currentVersion: state.currentVersion,
    bannerVisible: state.available !== null && state.dismissedVersion !== state.available.version,
    install: state.install,
    dismiss,
    installAndRestart,
    checkNow,
  }), [state, dismiss, installAndRestart, checkNow]);

  return <AppUpdateContext.Provider value={value}>{children}</AppUpdateContext.Provider>;
}

export function useAppUpdate(): AppUpdateValue {
  const value = useContext(AppUpdateContext);
  if (!value) throw new Error('useAppUpdate must be used within an AppUpdateProvider');
  return value;
}

/** The update state when a provider is mounted, null otherwise (pages that only show a banner). */
export function useAppUpdateOrNull(): AppUpdateValue | null {
  return useContext(AppUpdateContext);
}
