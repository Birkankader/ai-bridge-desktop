import { useCallback, useEffect, useId, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { useInRouterContext, useLocation } from 'react-router-dom';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { topLayerDepth } from '@/components/Dialog';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useWindowChrome } from '@/hooks/useWindowChrome';
import { useTranslation } from '@/i18n';
import { Route, pathToRoute } from '@/router/routes';
import { ProposalPane } from './ProposalPane';
import { closeReviewSheet, type ReviewSessionView, type ReviewSheetRequest } from './reviewSheetStore';
import { SessionFiles, TurnReview, useFileShortcuts, WorkingTreeReview } from './SessionReview';
import { SheetContext, splitPath, type SheetContextValue, type SheetNav, type SheetPill } from './SheetParts';
import { useProposalQueue } from './useProposalQueue';
import './reviewSheet.css';
import { Select } from '@/components/Select';

const WIDTH_KEY = 'aibridge:review-panel-width';
const MIN_WIDTH = 420;

function readPanelWidth(): number | null {
  try {
    const stored = Number(window.localStorage.getItem(WIDTH_KEY));
    return Number.isFinite(stored) && stored >= MIN_WIDTH ? stored : null;
  } catch {
    return null;
  }
}

function persistPanelWidth(width: number | null): void {
  try {
    if (width === null) window.localStorage.removeItem(WIDTH_KEY);
    else window.localStorage.setItem(WIDTH_KEY, String(Math.round(width)));
  } catch {
    // The width is a convenience; a private window forgets it.
  }
}

function isTextField(element: Element | null): boolean {
  return element instanceof HTMLElement
    && (element.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(element.tagName));
}

/**
 * Focus without a trap. The panel takes it on opening, unless the user is typing: a review can open by
 * itself (a proposal arriving), and it must not pull the caret out of the composer. On closing, focus
 * that was inside the panel goes back to where it came from.
 */
function usePanelFocus(root: RefObject<HTMLElement>): void {
  useEffect(() => {
    const opener = document.activeElement;
    if (!isTextField(opener)) root.current?.focus({ preventScroll: true });
    return () => {
      // The panel has left the document by now, so focus it held has fallen to the page.
      const active = document.activeElement;
      if ((active === null || active === document.body) && opener instanceof HTMLElement && opener.isConnected && opener !== document.body) {
        opener.focus({ preventScroll: true });
      }
    };
  }, [root]);
}

/**
 * Escape, while focus is in the panel: the innermost thing open in it, then the panel. Focus in the
 * conversation leaves the key to the conversation (the composer's stop, the waiting card's deny), and a
 * dialog above owns it. A line comment's own box closes itself. Not a dismissable layer on purpose: a
 * layer takes the key from everyone, wherever focus is, and this panel sits beside what the user reads.
 */
function usePanelEscape(root: RefObject<HTMLElement>, onEscape: () => void): void {
  useEffect(() => {
    // Focus falls to the page when the box that held it closes, and when the
    // user clicks plain text. The last place they were tells the two apart.
    let lastInside = true;
    const note = (event: Event) => {
      lastInside = event.target instanceof Node && !!root.current?.contains(event.target);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || topLayerDepth() > 0) return;
      const target = event.target instanceof Element ? event.target : document.activeElement;
      const onPage = !target || target === document.body;
      if (onPage ? !lastInside : !root.current?.contains(target) || target.closest('[data-line-comment]')) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      onEscape();
    };
    window.addEventListener('focusin', note, true);
    window.addEventListener('pointerdown', note, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('focusin', note, true);
      window.removeEventListener('pointerdown', note, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [root, onEscape]);
}

/** A review belongs to its conversation: another chat in this window closes it. */
function useCloseWithSession(): void {
  const sessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const opened = useRef(sessionId);
  useEffect(() => {
    if (opened.current && sessionId && sessionId !== opened.current) closeReviewSheet();
    if (sessionId) opened.current = sessionId;
  }, [sessionId]);
}

/** Settings and the project screens have no conversation for it to sit beside. */
function CloseOffChat() {
  const { pathname } = useLocation();
  useEffect(() => {
    const here = pathToRoute(pathname);
    if (here !== Route.NEW_SESSION && here !== Route.SESSION) closeReviewSheet();
  }, [pathname]);
  return null;
}

/** The inline-start edge of the panel: drag, or arrows, to share the window with the conversation. */
function WidthGrip({ root, onWidth }: { root: RefObject<HTMLElement>; onWidth: (width: number | null) => void }) {
  const { t } = useTranslation('review');
  const drag = useRef<{ x: number; width: number; sign: number } | null>(null);
  const widthNow = () => root.current?.getBoundingClientRect().width ?? MIN_WIDTH;
  const towardGrowth = () => (root.current && getComputedStyle(root.current).direction === 'rtl' ? 1 : -1);
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={t('panel.resize')}
      tabIndex={0}
      className="review-sheet-grip"
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture?.(event.pointerId);
        drag.current = { x: event.clientX, width: widthNow(), sign: towardGrowth() };
      }}
      onPointerMove={(event) => {
        const current = drag.current;
        if (current) onWidth(Math.max(MIN_WIDTH, current.width + current.sign * (event.clientX - current.x)));
      }}
      onPointerUp={() => {
        if (!drag.current) return;
        drag.current = null;
        persistPanelWidth(widthNow());
      }}
      onKeyDown={(event) => {
        if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
        event.preventDefault();
        const step = (event.key === 'ArrowLeft' ? -16 : 16) * towardGrowth() * -1;
        const next = Math.max(MIN_WIDTH, widthNow() - step);
        onWidth(next);
        persistPanelWidth(next);
      }}
      onDoubleClick={() => {
        onWidth(null);
        persistPanelWidth(null);
      }}
    />
  );
}

const VIEWS: readonly ReviewSessionView[] = ['conversation', 'turns', 'tree'];

/**
 * The review, beside the conversation (a flex sibling of the chat column in the app shell), so the
 * user can keep reading and typing. Not a dialog: no scrim, no trap, nothing behind it goes inert. It
 * owns Escape and the review's keys only while focus is in it; its expand control and a narrow window
 * take it to the full window, as an overlay. Closing never answers anything; a pending request stays
 * open. Because it occupies the window's corner, the window's own buttons move onto it (ShellHeader
 * gives them up while a review is open).
 */
export default function ReviewSheetFrame({ request }: { request: ReviewSheetRequest }) {
  const { t } = useTranslation(['review', 'settings']);
  const root = useRef<HTMLElement>(null);
  const titleId = useId();
  const escapeHandlers = useRef(new Set<() => boolean>());
  const chrome = useWindowChrome();
  const inRouter = useInRouterContext();

  const registerEscape = useCallback((handler: () => boolean) => {
    escapeHandlers.current.add(handler);
    return () => {
      escapeHandlers.current.delete(handler);
    };
  }, []);

  // The most recently registered handler is the innermost open thing.
  const onEscape = useCallback(() => {
    for (const handler of [...escapeHandlers.current].reverse()) {
      if (handler()) return;
    }
    closeReviewSheet();
  }, []);

  usePanelFocus(root);
  usePanelEscape(root, onEscape);
  useCloseWithSession();

  // Expansion is view state: it changes how much room the same review has, not what it shows or answers.
  const [expanded, setExpanded] = useState(false);
  const [width, setWidth] = useState(readPanelWidth);
  const [view, setView] = useState<ReviewSessionView>(request.mode === 'session' ? request.view ?? 'conversation' : 'conversation');

  const context = useMemo<SheetContextValue>(
    () => ({
      titleId,
      registerEscape,
      close: closeReviewSheet,
      expanded,
      toggleExpanded: () => setExpanded((value) => !value),
    }),
    [titleId, registerEscape, expanded],
  );

  const frameless = !!chrome && !chrome.decorated;
  const style = width === null ? undefined : ({ '--review-panel-width': `${width}px` } as CSSProperties);

  return (
    <aside
      ref={root}
      aria-labelledby={titleId}
      aria-label={t('sheet.label')}
      tabIndex={-1}
      className="review-sheet"
      style={style}
      data-review-sheet
      data-testid="review-sheet"
      data-mode={request.mode}
      data-expanded={expanded || undefined}
    >
      {inRouter && <CloseOffChat />}
      <WidthGrip root={root} onWidth={setWidth} />
      {(request.mode === 'session' || frameless) && (
        <div data-window-drag className="flex h-[44px] shrink-0 items-center gap-[4px] border-b border-border-subtle bg-surface-sunken ps-[12px]">
          {request.mode === 'session' && (
            <button type="button" data-no-window-drag className="review-back" onClick={closeReviewSheet}>
              <span aria-hidden="true" className="rtl:-scale-x-100">←</span> {t('settings:layout.backToChat')}
            </button>
          )}
          <WindowControls className="ms-auto" />
        </div>
      )}
      {request.mode === 'session' && (
        <div className="review-source">
          <h2 id={view === 'tree' ? titleId : undefined}>{t('views.title')}</h2>
          <label>{t('views.source')}
            <Select
              ariaLabel={t('views.source')}
              value={view}
              onChange={value => setView(value as ReviewSessionView)}
              options={VIEWS.map(candidate => ({ value: candidate, label: t(`views.${candidate}`) }))}
            />
          </label>
        </div>
      )}
      <SheetContext.Provider value={context}>
        {request.mode === 'proposal' && <ProposalMode toolUseId={request.toolUseId} />}
        {request.mode === 'session' && view === 'conversation' && (
          <SessionFiles files={request.files} focusPath={request.focusPath} empty={t('views.noChanges')} />
        )}
        {request.mode === 'session' && view === 'turns' && <TurnReview />}
        {request.mode === 'session' && view === 'tree' && <WorkingTreeReview focusPath={request.view === 'tree' ? request.focusPath : undefined} />}
      </SheetContext.Provider>
    </aside>
  );
}

/** One pending edit, and the others waiting behind it. */
function ProposalMode({ toolUseId }: { toolUseId: string }) {
  const { t } = useTranslation('review');
  const queue = useProposalQueue(toolUseId);
  const index = Math.max(0, queue.ids.indexOf(queue.currentId));

  // Everything answered: nothing left to review, so the sheet is done.
  useEffect(() => {
    if (queue.ids.length === 0) closeReviewSheet();
  }, [queue.ids.length]);

  const nav = useMemo<SheetNav>(() => {
    const pills: SheetPill[] = queue.ids.map((id, position) => {
      const entry = queue.proposals.find((p) => p.toolUseId === id);
      const { name } = splitPath(entry?.filePath ?? id);
      return {
        key: id,
        label: name,
        title: entry?.filePath ?? id,
        added: entry?.added ?? 0,
        removed: entry?.removed ?? 0,
        tag: position > index ? t('files.next') : undefined,
      };
    });
    return { pills, index, onSelect: (i) => queue.select(queue.ids[i]) };
  }, [queue, index, t]);

  useFileShortcuts(queue.ids.length, index, nav.onSelect);

  return (
    <>
      {queue.ids.map((id) => (
        <ProposalPane
          key={id}
          toolUseId={id}
          nav={nav}
          active={id === queue.currentId}
          onResolved={() => queue.markResolved(id)}
        />
      ))}
    </>
  );
}
