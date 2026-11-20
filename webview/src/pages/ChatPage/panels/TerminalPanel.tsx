import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
} from 'react';
import { PlusIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useThemeContext } from '@/contexts/ThemeContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useWindowChrome } from '@/hooks/useWindowChrome';
import { MessageType } from '@/shared';
import { DEFAULT_SETTINGS, SettingKey } from '@/types/settings';
import { useTranslation } from '@/i18n';
import { PanelChrome } from './PanelChrome';
import {
  readPanelHeight,
  setPanelOpen,
  usePanelOpen,
} from './panelState';
import { createTerminalWrites } from './terminalWrites';
import type { XtermViewProps } from './XtermView';

type XtermComponent = ComponentType<XtermViewProps>;

// xterm is a large module: it is fetched the first time a terminal tab renders,
// never during the app's startup. A failed fetch is not cached, so a retry can work.
let xtermLoader: Promise<{ default: XtermComponent }> | null = null;
function loadXterm(): Promise<{ default: XtermComponent }> {
  xtermLoader ??= import('./XtermView').catch((error: unknown) => {
    xtermLoader = null;
    throw error;
  });
  return xtermLoader;
}

/** The most early output kept per terminal while its xterm instance is loading. */
const MAX_BACKLOG = 256 * 1024;
/** How much of that cap is kept from the beginning (the cursor query and the prompt). */
const BACKLOG_HEAD = 64 * 1024;

interface TerminalTab {
  id: string;
  title: string;
}

interface OpenAnswer {
  status?: string;
  error?: string;
  terminal?: { id?: string; title?: string };
}

interface OutputPayload {
  terminalId?: string;
  data?: string;
  exitCode?: number | null;
}

/**
 * The user's own terminal panel: tabs of real shells in the project folder.
 *
 * These shells are the user's, not the agent's: they are not sandboxed and the
 * model never sees them. A panel that is closed stays mounted (hidden) so its
 * scrollback and its shells survive across reopens; the shells end when the
 * window does, or when the tab is closed.
 */
export function TerminalPanel() {
  const { t } = useTranslation('chat');
  const { send, sendRaw, subscribe } = useBridgeContext();
  const { settings } = useSettings();
  const { isDark } = useThemeContext();
  const chrome = useWindowChrome();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const open = usePanelOpen('terminal');

  const [tabs, setTabs] = useState<TerminalTab[]>([]);
  const [active, setActive] = useState<string | null>(null);
  const [exited, setExited] = useState<Record<string, number | null>>({});
  const [error, setError] = useState<string | null>(null);
  const [height, setHeight] = useState(() => readPanelHeight('terminal'));
  const writers = useRef(new Map<string, (data: string) => void>());
  // Output that arrived before xterm mounted (the shell's first prompt, and anything
  // typed while the lazy chunk loads) waits here instead of being thrown away.
  const backlog = useRef(new Map<string, string>());
  const opening = useRef(false);
  const [Xterm, setXterm] = useState<XtermComponent | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);

  const fontSize = settings[SettingKey.FONT_SIZE] ?? DEFAULT_SETTINGS[SettingKey.FONT_SIZE];

  // A chunk that cannot load must say so: the shell waits for its emulator's cursor reply, so a
  // terminal box that never answers would sit empty forever.
  useEffect(() => {
    let live = true;
    void loadXterm()
      .then((module) => {
        if (live) setXterm(() => module.default);
      })
      .catch(() => {
        if (live) setLoadFailed(true);
      });
    return () => {
      live = false;
    };
  }, []);

  // One ordered queue per terminal: keystrokes of one terminal are sent one batch at
  // a time, in the order they were typed (the host runs handlers concurrently).
  const writes = useMemo(
    () =>
      createTerminalWrites((terminalId, data) =>
        send(MessageType.TERMINAL_WRITE, { terminalId, data }, { timeout: 10_000 }),
      ),
    [send],
  );

  const openTerminal = useCallback(async () => {
    if (!workingDir || opening.current) return;
    opening.current = true;
    setError(null);
    try {
      const answer = await send<OpenAnswer>(MessageType.TERMINAL_OPEN, {
        workingDir,
        cols: 80,
        rows: 24,
      });
      const id = answer?.terminal?.id;
      if (answer?.status !== 'ok' || !id) {
        setError(answer?.error || t('terminal.openFailed'));
        return;
      }
      setTabs((current) => [
        ...current,
        { id, title: answer.terminal?.title || t('terminal.title') },
      ]);
      setActive(id);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : t('terminal.openFailed'));
    } finally {
      opening.current = false;
    }
  }, [send, t, workingDir]);

  // The first opening of the panel starts a shell; a project change starts over.
  useEffect(() => {
    if (open && tabs.length === 0) void openTerminal();
  }, [open, tabs.length, openTerminal]);

  // A different project is a different terminal: the old shells belong to the
  // folder they were opened in, so they end rather than silently follow the chat.
  const tabsRef = useRef<TerminalTab[]>([]);
  useEffect(() => {
    tabsRef.current = tabs;
  }, [tabs]);
  const project = useRef(workingDir);
  useEffect(() => {
    if (project.current === workingDir) return;
    project.current = workingDir;
    for (const tab of tabsRef.current) {
      void send(MessageType.TERMINAL_CLOSE, { terminalId: tab.id }).catch(() => undefined);
      writes.forget(tab.id);
      backlog.current.delete(tab.id);
    }
    setTabs([]);
    setActive(null);
    setExited({});
  }, [workingDir, send, writes]);

  useEffect(() => {
    return subscribe(MessageType.TERMINAL_OUTPUT, (message) => {
      const payload = (message.payload ?? {}) as OutputPayload;
      const id = payload.terminalId;
      if (!id) return;
      if (typeof payload.data === 'string' && payload.data) {
        const write = writers.current.get(id);
        if (write) write(payload.data);
        else {
          const queued = (backlog.current.get(id) ?? '') + payload.data;
          // Past the cap, keep the beginning (the console's cursor query and the prompt)
          // and the most recent output; only the middle is dropped.
          const overflow = queued.length - MAX_BACKLOG;
          backlog.current.set(
            id,
            overflow <= 0
              ? queued
              : queued.slice(0, BACKLOG_HEAD) + queued.slice(queued.length - (MAX_BACKLOG - BACKLOG_HEAD)),
          );
        }
      }
      if (payload.exitCode !== undefined && payload.exitCode !== null) {
        setExited((current) => ({ ...current, [id]: payload.exitCode ?? null }));
      }
    });
  }, [subscribe]);

  const register = useCallback((id: string, write: ((data: string) => void) | null) => {
    if (write) {
      writers.current.set(id, write);
      const queued = backlog.current.get(id);
      backlog.current.delete(id);
      if (queued) write(queued);
    } else {
      writers.current.delete(id);
    }
  }, []);

  const onInput = useCallback(
    (id: string, data: string) => {
      writes.push(id, data);
    },
    [writes],
  );

  const onResize = useCallback(
    (id: string, cols: number, rows: number) => {
      sendRaw(MessageType.TERMINAL_RESIZE, { terminalId: id, cols, rows });
    },
    [sendRaw],
  );

  const closeTab = useCallback(
    (id: string) => {
      void send(MessageType.TERMINAL_CLOSE, { terminalId: id }).catch(() => undefined);
      writers.current.delete(id);
      writes.forget(id);
      backlog.current.delete(id);
      const next = tabs.filter((tab) => tab.id !== id);
      setTabs(next);
      if (active === id) setActive(next[0]?.id ?? null);
      if (next.length === 0) setPanelOpen('terminal', false);
      setExited((current) => {
        const { [id]: _gone, ...rest } = current;
        return rest;
      });
    },
    [active, send, tabs, writes],
  );

  const closePanel = useCallback(() => setPanelOpen('terminal', false), []);

  return (
    <div className={open ? 'contents' : 'hidden'}>
      <PanelChrome
        id="terminal"
        title={t('terminal.title')}
        height={height}
        onHeight={setHeight}
        onClose={closePanel}
        footer={
          <div className="flex min-w-0 items-center gap-1" role="tablist" aria-label={t('terminal.title')}>
            {tabs.map((tab) => (
              <span
                key={tab.id}
                className={`group flex min-w-0 items-center gap-1 rounded px-1.5 py-0.5 text-caption ${
                  active === tab.id
                    ? 'bg-surface-hover text-text-primary'
                    : 'text-text-secondary hover:bg-surface-hover'
                }`}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={active === tab.id}
                  onClick={() => setActive(tab.id)}
                  className="max-w-[10rem] truncate focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                  title={
                    exited[tab.id] === undefined
                      ? tab.title
                      : t('terminal.exitedCode', { code: String(exited[tab.id]) })
                  }
                >
                  {tab.title}
                  {exited[tab.id] !== undefined && <span aria-hidden> ·</span>}
                </button>
                <button
                  type="button"
                  onClick={() => closeTab(tab.id)}
                  aria-label={t('terminal.closeTab')}
                  title={t('terminal.closeTab')}
                  className="rounded p-0.5 text-text-tertiary hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                >
                  <XMarkIcon className="h-3 w-3" />
                </button>
              </span>
            ))}
            <button
              type="button"
              onClick={() => void openTerminal()}
              aria-label={t('terminal.newTab')}
              title={t('terminal.newTab')}
              className="rounded p-0.5 text-text-tertiary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              <PlusIcon className="h-4 w-4" />
            </button>
          </div>
        }
      >
        <div
          data-terminal-panel
          className="relative flex min-h-0 flex-1 flex-col bg-surface-base"
        >
          {error && (
            <p role="alert" className="px-3 py-2 text-label text-state-error-fg">
              {error}
            </p>
          )}
          {tabs.length === 0 && !error && (
            <p className="px-3 py-2 text-label text-text-secondary">
              {t('terminal.empty')}
            </p>
          )}
          {loadFailed ? (
            <p role="alert" className="px-3 py-2 text-label text-state-error-fg">
              {t('terminal.loadFailed')}
            </p>
          ) : !Xterm ? (
            <p className="px-3 py-2 text-label text-text-secondary">
              {t('terminal.loading')}
            </p>
          ) : (
            tabs.map((tab) => (
              <div
                key={tab.id}
                data-terminal-id={tab.id}
                className={`min-h-0 flex-1 ${active === tab.id ? 'flex' : 'hidden'}`}
              >
                <Xterm
                  terminalId={tab.id}
                  dark={isDark}
                  fontSize={fontSize}
                  platform={chrome?.platform ?? null}
                  workingDir={workingDir}
                  onInput={onInput}
                  onResize={onResize}
                  register={register}
                />
              </div>
            ))
          )}
        </div>
      </PanelChrome>
    </div>
  );
}
