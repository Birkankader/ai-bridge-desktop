import { useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import toast from 'react-hot-toast';
import { getAdapter } from '@/adapters';
import { useTranslation } from '@/i18n';
import { shortcutMatches } from '@/shortcuts/registry';
import { insertIntoComposer } from '../ChatInput/composerEvents';
import { resolveFilePath } from '../message-renderers/utils/tokenizeMessagePaths';
import { terminalLinkProvider, terminalSelectionForChat, type TerminalLinkTarget } from './terminalLinks';
import { registerTerminalPaste, setTerminalSelection } from './terminalSelection';
import type { TerminalWriter } from './terminalStore';

const DARK = {
  background: '#0b0b0d',
  foreground: '#e6e6e6',
  cursor: '#f5f5f5',
  selectionBackground: '#3b3b4a',
  black: '#1c1c1c',
  red: '#e06c75',
  green: '#98c379',
  yellow: '#e5c07b',
  blue: '#61afef',
  magenta: '#c678dd',
  cyan: '#56b6c2',
  white: '#dcdfe4',
};

const LIGHT = {
  background: '#ffffff',
  foreground: '#24292f',
  cursor: '#24292f',
  selectionBackground: '#c8d7ea',
  black: '#24292f',
  red: '#cf222e',
  green: '#116329',
  yellow: '#7d4e00',
  blue: '#0550ae',
  magenta: '#8250df',
  cyan: '#1b7c83',
  white: '#6e7781',
};

/**
 * The app's code font (`--ide-font-code`). Spelled out, never `var(--…)`: xterm
 * measures a cell on a canvas, and a canvas cannot resolve a CSS variable — the
 * invalid family would fall back to the browser's default font for measuring while
 * the visible glyphs kept DM Mono, so every letter sat in a cell of the wrong width.
 */
const MONO_FONT = "'DM Mono', 'Cascadia Mono', Consolas, 'SF Mono', Menlo, monospace";

export interface XtermViewProps {
  terminalId: string;
  dark: boolean;
  fontSize: number;
  /** The OS, from the window chrome: xterm must know which console is behind it. */
  platform: 'windows' | 'macos' | 'linux' | null;
  /** The folder the shell opened in: what a relative path in its output is read against. */
  workingDir?: string | null;
  /** What the user typed, on its way to the shell. */
  onInput: (terminalId: string, data: string) => void;
  onResize: (terminalId: string, cols: number, rows: number) => void;
  /**
   * Registers the writer for this terminal's output; called with null when the
   * view goes away, so a late push never writes into a disposed terminal.
   */
  register: (terminalId: string, write: TerminalWriter | null) => void;
}

/**
 * One real terminal emulator. This module is loaded lazily (see TerminalPanel),
 * so xterm and its styles are not part of the app's startup.
 *
 * Ctrl+Shift+C and Ctrl+Shift+V are the terminal's copy and paste: the browser
 * guard lets those keys through inside the panel, and this handler gives them the
 * shell's meaning instead (the selection, and the clipboard text).
 *
 * Ctrl or Cmd and a click follows a web link or a file path in the output, as in
 * Cursor's terminal; a plain click stays the terminal's. A selection can be sent to
 * the chat with its button or Ctrl+Shift+L: it goes into the draft, never straight to
 * the agent, which otherwise neither sees nor controls this shell.
 */
export default function XtermView({
  terminalId,
  dark,
  fontSize,
  platform,
  workingDir = null,
  onInput,
  onResize,
  register,
}: XtermViewProps) {
  const { t } = useTranslation('chat');
  const host = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const fit = useRef<FitAddon | null>(null);
  const [hasSelection, setHasSelection] = useState(false);
  // Read by handlers that live as long as the terminal does.
  const latest = useRef({ workingDir, t });
  latest.current = { workingDir, t };
  // The bundled web font may not be ready when the panel opens. xterm measures its
  // cell when the terminal opens and only re-measures when a font option changes, so
  // opening before the font is usable measures the fallback face and draws DM Mono.
  const [fontReady, setFontReady] = useState(() => typeof document === 'undefined' || !document.fonts);

  useEffect(() => {
    const fonts = typeof document === 'undefined' ? undefined : document.fonts;
    if (!fonts) return;
    let live = true;
    const timer = window.setTimeout(() => {
      if (live) setFontReady(true);
    }, 1000);
    void fonts
      .load(`${fontSize}px "DM Mono"`)
      .catch(() => undefined)
      .then(() => {
        if (!live) return;
        window.clearTimeout(timer);
        setFontReady(true);
      });
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [fontSize]);

  useEffect(() => {
    if (!fontReady) return;
    const element = host.current;
    if (!element) return;
    const term = new Terminal({
      cursorBlink: true,
      fontSize,
      fontFamily: MONO_FONT,
      theme: dark ? DARK : LIGHT,
      scrollback: 5000,
      // Tell xterm a real ConPTY is behind the shell, so it emulates that console, not winpty.
      ...(platform === 'windows' ? { windowsPty: { backend: 'conpty' as const } } : {}),
    });
    const fitAddon = new FitAddon();
    term.loadAddon(fitAddon);
    fit.current = fitAddon;
    term.open(element);
    let disposed = false;
    // Subscribe before the first fit: fitting resizes the terminal, which is what tells the
    // host the shell's real size. The shell starts at 80x24, so without this the first fit
    // was never sent and ConPTY stayed 80 columns wide.
    // Output that is drawn a second time holds the console's old questions (where is the cursor?);
    // the emulator answers them again, and the shell would read the answer as typing.
    let replaying = 0;
    const input = term.onData((data) => {
      if (replaying === 0) onInput(terminalId, data);
    });
    const resize = term.onResize(({ cols, rows }) => onResize(terminalId, cols, rows));
    const selection = term.onSelectionChange(() => {
      const text = term.getSelection();
      setTerminalSelection(terminalId, text);
      setHasSelection(text.trim() !== '');
    });
    const links = term.registerLinkProvider(terminalLinkProvider(term, {
      open: (target) => openTerminalLink(target, latest.current.workingDir, latest.current.t),
      hover: (over) => {
        element.title = over ? latest.current.t('terminal.linkHint') : '';
      },
    }));
    const fitNow = () => {
      if (disposed) return;
      // A hidden panel measures 0x0. `fit()` does not throw at zero: it proposes the minimum and
      // the terminal would shrink to about 2x1, which would then be sent to ConPTY as the shell's
      // size. Wait for a real size; the ResizeObserver fits it when the panel has one again.
      if (element.clientWidth === 0 || element.clientHeight === 0) return;
      const beforeRows = term.rows;
      try {
        fitAddon.fit();
      } catch {
        // A panel that goes away mid-fit; the next resize fits again.
        return;
      }
      // The panel's height changes when a card comes and goes. If the terminal grew,
      // the reflow can leave the viewport above the prompt; follow the bottom again.
      if (term.rows > beforeRows && term.buffer.active.viewportY < term.buffer.active.baseY) {
        term.scrollToBottom();
      }
    };
    fitNow();
    // The font is loaded; fit once the document's own font work has settled too.
    void (document.fonts?.ready ?? Promise.resolve()).then(fitNow);
    term.attachCustomKeyEventHandler((event) => {
      if (event.type !== 'keydown') return true;
      if (shortcutMatches('send-terminal-selection', event)) {
        const selected = term.getSelection();
        if (!selected.trim()) return true;
        event.preventDefault();
        sendSelectionToChat(term);
        return false;
      }
      if (!event.ctrlKey || !event.shiftKey) return true;
      const key = event.key.toLowerCase();
      if (key === 'c') {
        event.preventDefault();
        const selection = term.getSelection();
        if (selection) void navigator.clipboard?.writeText(selection).catch(() => undefined);
        return false;
      }
      if (key === 'v') {
        event.preventDefault();
        void navigator.clipboard
          ?.readText()
          .then((text) => {
            // The same path as the context menu's Paste: `paste` applies the terminal's
            // own bracketed-paste handling and sends the result through onData.
            if (text) term.paste(text);
          })
          .catch(() => undefined);
        return false;
      }
      return true;
    });
    terminal.current = term;
    register(terminalId, (data, replay) => {
      if (!replay) {
        term.write(data);
        return;
      }
      replaying += 1;
      term.write(data, () => { replaying -= 1; });
    });
    registerTerminalPaste(terminalId, (text) => term.paste(text));
    const observer = new ResizeObserver(() => {
      fitNow();
    });
    observer.observe(element);
    return () => {
      disposed = true;
      observer.disconnect();
      register(terminalId, null);
      registerTerminalPaste(terminalId, null);
      input.dispose();
      resize.dispose();
      selection.dispose();
      links.dispose();
      setTerminalSelection(terminalId, '');
      setHasSelection(false);
      term.dispose();
      terminal.current = null;
      fit.current = null;
    };
    // `onInput`, `onResize` and `register` are stable callbacks from the panel.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [terminalId, fontReady, platform]);

  useEffect(() => {
    const term = terminal.current;
    if (!term) return;
    term.options.theme = dark ? DARK : LIGHT;
    term.options.fontSize = fontSize;
    // The cell is as wide as the font is at that size: measure it again.
    requestAnimationFrame(() => {
      try {
        fit.current?.fit();
      } catch {
        // Hidden.
      }
    });
  }, [dark, fontSize]);

  return (
    <div className="relative h-full w-full">
      <div ref={host} className="workbench-terminal-host h-full w-full" dir="ltr" />
      {hasSelection && (
        <button
          type="button"
          data-terminal-add-to-chat
          // Pressing here must not take the selection away before the click reads it.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => {
            if (terminal.current) sendSelectionToChat(terminal.current);
          }}
          className="absolute end-3 top-2 z-10 rounded-md border border-border-default bg-surface-raised px-2 py-1 text-caption text-text-secondary shadow-sm hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {t('terminal.addToChat')}
        </button>
      )}
    </div>
  );
}

function sendSelectionToChat(term: Terminal): void {
  const selection = term.getSelection();
  if (!selection.trim()) return;
  insertIntoComposer(terminalSelectionForChat(selection));
  term.clearSelection();
}

function openTerminalLink(target: TerminalLinkTarget, workingDir: string | null, t: (key: string, options?: Record<string, unknown>) => string): void {
  const adapter = getAdapter();
  if (target.kind === 'url') {
    adapter.openUrl(target.url).catch((error: unknown) => {
      console.error('[XtermView] Failed to open a link:', error);
    });
    return;
  }
  const path = resolveFilePath(target.path, workingDir);
  adapter.openFile(path, target.line, target.column).catch((error: unknown) => {
    console.error('[XtermView] Failed to open a file:', error);
    toast.error(t('fileOpenFailed', { path }));
  });
}
