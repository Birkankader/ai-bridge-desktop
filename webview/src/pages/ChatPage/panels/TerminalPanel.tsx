import {
  useCallback,
  useEffect,
  useMemo,
  useState,
  type ComponentType,
} from 'react';
import { PlusIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useRemoteContentHidden } from '@/api/bridge/remoteContent';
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
import {
  activeTerminalOf,
  closeTerminal,
  isOpening,
  openTerminal,
  registerTerminal,
  selectTerminal,
  terminalErrorOf,
  terminalsOf,
  useTerminals,
  type TerminalTab,
} from './terminalStore';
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

/**
 * The user's own terminal panel: tabs of real shells in the project folder.
 *
 * These shells are the user's, not the agent's: they are not sandboxed and the
 * model never sees them. The shells and what they printed are kept in
 * `terminalStore`, so they go on while the panel is closed, another page is open
 * or a chat of another project is on screen; the panel draws the ones of this
 * chat's folder. They end when the window does, or when the tab is closed.
 */
export function TerminalPanel() {
  const { t } = useTranslation('chat');
  const { send, sendRaw } = useBridgeContext();
  const { settings } = useSettings();
  const { isDark } = useThemeContext();
  const chrome = useWindowChrome();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const open = usePanelOpen('terminal');
  // The computer refuses this device a shell, so none is asked for.
  const contentHidden = useRemoteContentHidden();

  const terminals = useTerminals();
  const tabs = terminalsOf(terminals, workingDir);
  const active = activeTerminalOf(terminals, workingDir);
  const error = terminalErrorOf(terminals, workingDir);
  const [height, setHeight] = useState(() => readPanelHeight('terminal'));
  const [Xterm, setXterm] = useState<XtermComponent | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);

  const fontSize = settings[SettingKey.FONT_SIZE] ?? DEFAULT_SETTINGS[SettingKey.FONT_SIZE];

  // A chunk that cannot load must say so: the shell waits for its emulator's cursor reply, so a
  // terminal box that never answers would sit empty forever.
  useEffect(() => {
    if (contentHidden) return;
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
  }, [contentHidden]);

  // One ordered queue per terminal: keystrokes of one terminal are sent one batch at
  // a time, in the order they were typed (the host runs handlers concurrently).
  const writes = useMemo(
    () =>
      createTerminalWrites((terminalId, data) =>
        send(MessageType.TERMINAL_WRITE, { terminalId, data }, { timeout: 10_000 }),
      ),
    [send],
  );

  const openShell = useCallback(() => {
    if (workingDir) void openTerminal(send, workingDir, t('terminal.openFailed'));
  }, [send, t, workingDir]);

  // The panel starts a shell where the folder has none, unless a command is on its way there.
  useEffect(() => {
    if (open && !contentHidden && workingDir && tabs.length === 0 && !isOpening(workingDir)) openShell();
  }, [open, contentHidden, workingDir, tabs.length, openShell]);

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

  const closeTab = (id: string) => {
    writes.forget(id);
    if (tabs.length === 1) setPanelOpen('terminal', false);
    closeTerminal(send, id);
  };

  /** What the shell of a tab is doing, for its tooltip. */
  const hintOf = (tab: TerminalTab) => [
    tab.run?.command ?? tab.title,
    tab.exitCode === undefined ? '' : t('terminal.exitedCode', { code: String(tab.exitCode) }),
  ].filter(Boolean).join('\n');

  const closePanel = useCallback(() => setPanelOpen('terminal', false), []);

  if (contentHidden) {
    return (
      <div className={open ? 'contents' : 'hidden'}>
        <PanelChrome id="terminal" title={t('terminal.title')} height={height} onHeight={setHeight} onClose={closePanel}>
          <p data-contents-hidden className="px-3 py-2 text-label text-text-secondary">{t('contentsHidden.terminal')}</p>
        </PanelChrome>
      </div>
    );
  }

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
                  onClick={() => { if (workingDir) selectTerminal(workingDir, tab.id); }}
                  className="max-w-[10rem] truncate focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                  title={hintOf(tab)}
                >
                  {tab.title || t('terminal.title')}
                  {tab.exitCode !== undefined && (
                    <span aria-hidden className={!tab.run ? '' : tab.exitCode === 0 ? 'text-state-success-fg' : 'text-state-error-fg'}>
                      {!tab.run ? ' ·' : tab.exitCode === 0 ? ' ✓' : ' ✕'}
                    </span>
                  )}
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
              onClick={openShell}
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
            // The shells of other folders keep their emulator too, out of sight.
            terminals.tabs.map((tab) => (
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
                  workingDir={tab.workingDir}
                  onInput={onInput}
                  onResize={onResize}
                  register={registerTerminal}
                />
              </div>
            ))
          )}
        </div>
      </PanelChrome>
    </div>
  );
}
