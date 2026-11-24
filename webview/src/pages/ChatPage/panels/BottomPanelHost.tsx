import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { ArrowDownOnSquareIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { summarizeSessionChanges, type SessionFileChange } from '../changes/sessionChanges';
import { ChangesPanel } from './ChangesPanel';
import { TerminalPanel } from './TerminalPanel';
import { FilesPanel } from './FilesPanel';
import { GitPanel } from './GitPanel';
import { PreviewPanel } from './PreviewPanel';
import {
  PANEL_IDS,
  SIDE_DEFAULT_PX,
  closePanels,
  setPanelDock,
  setPanelOpen,
  setSidePanelWidth,
  sideDockPanelId,
  sideDockTabId,
  sidePanelWidth,
  useOpenPanel,
  usePanelDock,
  useSideDockWidth,
  type BottomPanelId,
} from './panelState';

const NO_CHANGES: readonly SessionFileChange[] = [];

/** The chat keeps at least this much width beside the side dock. */
export const CHAT_MIN_PX = 360;

/** The i18n key (chat namespace) of each panel's name, as the top bar's menu names them. */
const TITLE_KEY: Record<BottomPanelId, string> = {
  changes: 'changes.title',
  terminal: 'terminal.title',
  files: 'files.title',
  git: 'git.title',
  preview: 'preview.title',
};

/** The side dock's tabs share one narrow row: a tab whose title is long says less there, its title in full on hover. */
const TAB_KEY: Partial<Record<BottomPanelId, string>> = {
  preview: 'panels.previewTab',
};

const ICON_BUTTON = 'grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[6px] text-text-tertiary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/**
 * The tab an arrow key, Home or End moves the focus to, or null for another key. The arrows follow
 * the reading direction and wrap around.
 */
export function tabAfterKey(key: string, current: number, count: number, rtl: boolean): number | null {
  if (key === 'Home') return 0;
  if (key === 'End') return count - 1;
  if (key !== 'ArrowLeft' && key !== 'ArrowRight') return null;
  const forward = (key === 'ArrowRight') !== rtl;
  return (current + (forward ? 1 : count - 1)) % count;
}

/**
 * The side dock's own row: a tab for each panel, then where to dock and close.
 *
 * The tabs are one stop of the Tab key: the open panel's tab takes the focus, the arrow keys (Home,
 * End) move it along the row, and Enter or Space opens the focused panel. Moving the focus opens
 * nothing, because a panel's first opening starts its work (a shell, a `git status`).
 */
function SideDockTabs({ open, changes }: { open: BottomPanelId | null; changes: readonly SessionFileChange[] }) {
  const { t } = useTranslation('chat');
  const summary = useMemo(() => summarizeSessionChanges(changes), [changes]);
  // The Changes tab says how many files the conversation changed, and turns to the waiting colour
  // while one waits for an answer: the tab is where they are, whether or not it is the one open.
  const badge = summary.files > 0 && (
    <span
      data-changes-count
      aria-label={summary.pending > 0 ? t('changes.waiting', { count: summary.pending }) : t('changes.summary', { count: summary.files })}
      className={`ms-1.5 inline-grid min-w-[18px] place-items-center rounded-full px-1 text-caption font-semibold tabular-nums ${summary.pending > 0 ? 'bg-state-pending-bg text-state-pending-fg' : 'bg-surface-hover text-text-secondary'}`}
    >
      {summary.pending > 0 ? summary.pending : summary.files}
    </span>
  );
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const tabs = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]'));
    const current = tabs.indexOf(document.activeElement as HTMLElement);
    if (current < 0) return;
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const next = tabAfterKey(event.key, current, tabs.length, rtl);
    if (next === null) return;
    event.preventDefault();
    tabs[next].focus();
  };
  return (
    <div className="flex h-[36px] shrink-0 items-center gap-1 border-b border-border-default bg-surface-sunken px-1.5">
      <div role="tablist" aria-label={t('panels.tabs')} onKeyDown={onKeyDown} className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto [scrollbar-width:none] [&::-webkit-scrollbar]:hidden">
        {PANEL_IDS.map((id) => (
          <button
            key={id}
            id={sideDockTabId(id)}
            type="button"
            role="tab"
            aria-selected={open === id}
            aria-controls={sideDockPanelId(id)}
            tabIndex={open === id ? 0 : -1}
            data-panel-tab={id}
            title={TAB_KEY[id] ? t(TITLE_KEY[id]) : undefined}
            onClick={() => setPanelOpen(id, true)}
            className={`shrink-0 rounded-[6px] px-2 py-1 text-label focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${open === id ? 'bg-surface-pressed font-medium text-text-primary' : 'text-text-secondary hover:bg-surface-hover hover:text-text-primary'}`}
          >
            {t(TAB_KEY[id] ?? TITLE_KEY[id])}
            {id === 'changes' && badge}
          </button>
        ))}
      </div>
      <button type="button" onClick={() => setPanelDock('bottom')} title={t('panels.dockBottom')} aria-label={t('panels.dockBottom')} className={ICON_BUTTON}>
        <ArrowDownOnSquareIcon width={16} height={16} aria-hidden="true" />
      </button>
      <button type="button" onClick={closePanels} title={t('panels.close')} aria-label={t('panels.close')} className={ICON_BUTTON}>
        <XMarkIcon width={16} height={16} aria-hidden="true" />
      </button>
    </div>
  );
}

/**
 * The chat's panels: what the conversation changed, the user's terminal, the project file panel,
 * the Git panel and the controls of the browser preview. Docked on the side they are one tabbed panel beside the chat; docked at
 * the bottom they are the foot of the chat, one at a time.
 *
 * Once any has been opened they stay mounted while hidden, so a terminal keeps
 * its scrollback and its shells, the file tree keeps its open folders and a commit
 * message half written is still there. Before that nothing is mounted: a chat that
 * never uses them pays for nothing (and fetches no directory, runs no `git`).
 *
 * The four panels keep their place in the tree whichever way they are docked (one wrapper, whose
 * layout changes), so moving the dock does not start them again.
 *
 * `top` is where the side dock starts: under the chat's header. `end` is what already stands at
 * the chat's inline end (a docked task board), which the side dock sits beside. `changes` are the
 * files the conversation changed, as the changes bar above the composer counts them.
 */
export function BottomPanelHost({ top = 0, end = 0, changes = NO_CHANGES }: { top?: number; end?: number; changes?: readonly SessionFileChange[] }) {
  const { t } = useTranslation('chat');
  const dock = usePanelDock();
  const open = useOpenPanel();
  const width = useSideDockWidth();
  const [everOpened, setEverOpened] = useState(open !== null);
  useEffect(() => {
    if (open !== null) setEverOpened(true);
  }, [open]);
  const drag = useRef<{ startX: number; startWidth: number; rtl: boolean } | null>(null);
  if (!everOpened) return null;

  const side = dock === 'right';
  const shown = side && open !== null;
  const resize = (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={t('panels.resizeSide')}
      tabIndex={0}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { startX: event.clientX, startWidth: sidePanelWidth(), rtl: getComputedStyle(event.currentTarget).direction === 'rtl' };
      }}
      onPointerMove={(event) => {
        const current = drag.current;
        if (!current) return;
        // The dock is at the inline end: dragging towards the chat widens it.
        const moved = event.clientX - current.startX;
        setSidePanelWidth(current.startWidth + (current.rtl ? moved : -moved), false);
      }}
      onPointerUp={() => {
        if (!drag.current) return;
        drag.current = null;
        setSidePanelWidth(sidePanelWidth(), true);
      }}
      onKeyDown={(event) => {
        if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
        event.preventDefault();
        const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
        const wider = (event.key === 'ArrowLeft') !== rtl;
        setSidePanelWidth(sidePanelWidth() + (wider ? 16 : -16), true);
      }}
      onDoubleClick={() => setSidePanelWidth(SIDE_DEFAULT_PX, true)}
      className="absolute inset-y-0 -start-1 z-10 w-2 cursor-col-resize touch-none focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
    />
  );

  return (
    <div
      data-panel-host={dock}
      className={side
        ? (shown ? 'absolute bottom-0 z-20 flex flex-col border-s border-border-default bg-surface-base' : 'hidden')
        : 'contents'}
      style={shown ? { top, insetInlineEnd: end, width: `min(${width}px, calc(100% - ${end + CHAT_MIN_PX}px))` } : undefined}
    >
      {shown && resize}
      {shown && <SideDockTabs open={open} changes={changes} />}
      <ChangesPanel changes={changes} />
      <TerminalPanel />
      <FilesPanel />
      <GitPanel />
      <PreviewPanel />
    </div>
  );
}
