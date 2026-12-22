import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { Outlet, useLocation } from 'react-router-dom';
import { Route, isBoardRoute, isSettingsRoute, isTeamsRoute, pathToRoute } from '@/router/routes';
import { useDismissableLayer } from '../Dialog';
import { useInert } from '../useInert';
import { useProjectsList } from '@/hooks/useProjectsList';
import {
  AppShellContext,
  SessionActivityContext,
  type AppShellValue,
  type SessionActivityValue,
} from './AppShellContext';
import { SessionRail } from './SessionRail';
import { RailToggleButton } from './RailToggleButton';
import { WindowControls } from './WindowControls';
import { ReviewSheetHost } from '../ReviewSheet';
import { WorkspaceDialogHost } from '../Workspaces/WorkspaceDialogHost';
import { ShellPalette } from './palette/ShellPalette';
import { UpdateBanner } from '../AppUpdate/UpdateBanner';
import { WhatsNewHost } from '../WhatsNew/WhatsNewHost';
import { BugReportHost } from '../BugReport/BugReportHost';
import { OfficeFoosballProvider } from '@/pages/OfficePage/foosball/OfficeFoosball';
import { OfficeMusicProvider } from '@/pages/OfficePage/OfficeMusic';
import { OfficeNoticeHost } from '@/pages/OfficePage/OfficeNotice';
import {
  NARROW_QUERY,
  TOGGLE_RAIL_EVENT,
  persistRailCollapsed,
  readRailCollapsed,
  readRailWidth,
} from './railState';

function matchesNarrow(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function'
    && window.matchMedia(NARROW_QUERY).matches;
}

/** Whether the window is narrow enough that the rail is a drawer, kept current as it is resized. */
function useNarrow(): boolean {
  const [narrow, setNarrow] = useState(matchesNarrow);
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia(NARROW_QUERY);
    const update = () => setNarrow(query.matches);
    update();
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  }, []);
  return narrow;
}

/**
 * The app shell around the chat routes (board 2A): the session rail on the
 * left and the routed screen in the rest, which is the conversation column or,
 * with no project chosen yet, the project selector.
 *
 * It is a layout route, so moving between sessions changes only what is in the
 * main area; the rail, its scroll position and its project list stay put.
 *
 * The rail takes its width (288px at first, resizable) from the conversation. Collapsing it is remembered
 * (per webview, in localStorage). On a narrow window (900px and below) it
 * stops taking room and becomes a drawer over the conversation instead, opened
 * and closed with the same button and shortcut but not remembered.
 */
export function AppShell() {
  const narrow = useNarrow();
  const location = useLocation();
  const railId = useId();
  const [collapsed, setCollapsed] = useState(readRailCollapsed);
  // The docked rail's live width, reported by the rail (it is resizable).
  const [railWidth, setRailWidth] = useState(readRailWidth);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [waiting, setWaiting] = useState(false);

  // A drawer left open does not come back when the window is widened again.
  useEffect(() => {
    if (!narrow) setDrawerOpen(false);
  }, [narrow]);

  const railVisible = narrow ? drawerOpen : !collapsed;

  // The project list is requested the first time the rail is shown, not before:
  // a window that opens with the rail collapsed does not spend the request.
  const [everVisible, setEverVisible] = useState(railVisible);
  if (railVisible && !everVisible) setEverVisible(true);
  const projects = useProjectsList(everVisible);

  const setRailVisible = useCallback((visible: boolean) => {
    if (narrow) {
      setDrawerOpen(visible);
      return;
    }
    setCollapsed(!visible);
    persistRailCollapsed(!visible);
  }, [narrow]);

  const toggleRail = useCallback(() => setRailVisible(!railVisible), [railVisible, setRailVisible]);
  const showRail = useCallback(() => setRailVisible(true), [setRailVisible]);
  const hideRail = useCallback(() => setRailVisible(false), [setRailVisible]);

  // The shortcut and the palette item both arrive as this event.
  useEffect(() => {
    window.addEventListener(TOGGLE_RAIL_EVENT, toggleRail);
    return () => window.removeEventListener(TOGGLE_RAIL_EVENT, toggleRail);
  }, [toggleRail]);

  // The drawer is a modal layer over the conversation: Escape closes it, focus
  // is trapped inside it and returns to where it was, and the conversation behind
  // it is inert (so nothing there, a card's answer keys included, takes the key
  // meant for the drawer). Docked, the rail is just part of the page.
  //
  // The rail is found by id: SessionRail owns the element, and a lookup keeps
  // this shell working with anything standing in for it. The inert hook goes
  // first (see useInert).
  const drawerActive = narrow && drawerOpen;
  const mainRef = useRef<HTMLDivElement>(null);
  const railRef = useMemo<RefObject<HTMLElement>>(
    () => ({ get current() { return document.getElementById(railId); } }),
    [railId],
  );
  useInert(() => mainRef.current, drawerActive);
  useDismissableLayer({ enabled: drawerActive, root: railRef, onClose: hideRail, modal: true, initialFocus: railRef });

  // The drawer gives focus back to whatever opened it. If that control is gone by
  // now (a toggle drawn only while the rail is away unmounts when the drawer
  // opens), focus would be left on the page body, and a keyboard user starts again
  // from the top. The toggle that comes back in its place takes it instead. This
  // runs after the two hooks above have given theirs (their cleanups come first).
  const wasDrawerActive = useRef(false);
  useLayoutEffect(() => {
    if (drawerActive) {
      wasDrawerActive.current = true;
      return;
    }
    if (!wasDrawerActive.current) return;
    wasDrawerActive.current = false;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    document.querySelector<HTMLElement>(`[aria-controls="${railId}"]`)?.focus();
  }, [drawerActive, railId]);

  const value = useMemo<AppShellValue>(
    () => ({ railVisible, narrow, toggleRail, showRail, hideRail, railId, projects }),
    [railVisible, narrow, toggleRail, showRail, hideRail, railId, projects],
  );
  const activity = useMemo<SessionActivityValue>(() => ({ waiting, setWaiting }), [waiting]);

  // The conversation draws its own header, which carries the toggle while the
  // rail is away. Every other screen gets a thin bar for it, except settings,
  // whose own header row carries the toggle (SettingsHeader).
  const here = pathToRoute(location.pathname);
  // The Teams page and the board draw their own header row too, like settings.
  const settingsRoute = isSettingsRoute(here) || isTeamsRoute(here) || isBoardRoute(here);
  const onChatRoute = here === Route.NEW_SESSION || here === Route.SESSION;

  return (
    <AppShellContext.Provider value={value}>
      <SessionActivityContext.Provider value={activity}>
        <div
          data-app-shell
          // The fixed-position pieces of the chat that anchor to the window's
          // start edge (the model picker) read this to stay clear of the rail.
          style={{ '--shell-rail-offset': railVisible && !narrow ? `${railWidth}px` : '0px' } as CSSProperties}
          // Clipped, not hidden: an `overflow: hidden` box can still be scrolled by script,
          // and a scrollIntoView or focus() deep inside once lifted the whole shell this way
          // (the composer at the top of the window, the rail cut off). `clip` never scrolls.
          className="relative flex h-full w-full overflow-clip bg-surface-base text-text-primary"
        >
          {narrow && drawerOpen && (
            <div
              aria-hidden="true"
              data-testid="rail-scrim"
              onClick={hideRail}
              className="fixed inset-0 z-[34] bg-overlay-scrim"
            />
          )}
          {/* The office's music plays over every page, so a song goes on from one to the next. */}
          <OfficeMusicProvider>
            {/* A colleague's call to foosball, and the match, reach the user on any page too. */}
            <OfficeFoosballProvider>
            <SessionRail onWidthChange={setRailWidth} />
            <div ref={mainRef} className="relative flex min-w-0 flex-1 flex-col">
              {/* Kept while the drawer is open too: it is what the drawer hands focus back to. */}
              {/* The title bar of every screen without a header of its own (the project
                  first screen and the no-project page). The toggle is there while the
                  rail is away; the window buttons are always. */}
              {!onChatRoute && !settingsRoute && (
                <div data-window-drag className="flex h-[44px] shrink-0 items-center ps-2 pe-0">
                  {(!railVisible || narrow) && <RailToggleButton />}
                  <WindowControls className="ms-auto" />
                </div>
              )}
              {/* A newer AI Bridge, on every screen of the shell but the conversation, which offers
                  it in its own BannerArea (under its header). Settings draws it under its own
                  header, in SettingsLayout. */}
              {!onChatRoute && !settingsRoute && <UpdateBanner />}
              <div className="relative min-h-0 flex-1">
                <Outlet />
              </div>
            </div>
            </OfficeFoosballProvider>
          </OfficeMusicProvider>
          <ReviewSheetHost />
          <WorkspaceDialogHost />
          <ShellPalette />
          <WhatsNewHost />
          <BugReportHost />
          {/* Once, at the first start with an office server: the office is on, and what it sends. */}
          <OfficeNoticeHost />
        </div>
      </SessionActivityContext.Provider>
    </AppShellContext.Provider>
  );
}
