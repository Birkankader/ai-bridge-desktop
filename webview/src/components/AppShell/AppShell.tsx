import { useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react';
import { Outlet, useLocation } from 'react-router-dom';
import { Route, isBoardRoute, isSettingsRoute, isTeamsRoute, pathToRoute } from '@/router/routes';
import { useDismissableLayer } from '../Dialog';
import { useInert } from '../useInert';
import { useOrganizationChanges } from '@/hooks/useOrganizationChanges';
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
import { SceneBackground } from '@/theme/SceneBackground';
import { useSceneTheme } from '@/theme/useSceneTheme';
import { OfficeNoticeHost } from '@/pages/OfficePage/OfficeNotice';
import { CHAT_MIN_PX } from '@/pages/ChatPage/panels/BottomPanelHost';
import { SIDE_DEFAULT_PX, useSideDockWidth } from '@/pages/ChatPage/panels/panelState';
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
 * Whether the docked rail would leave the side dock of a chat too little room for its tabs: less
 * than the width it opens at, or than the smaller one the user gave it. The shell measures itself,
 * because the page is enlarged with CSS zoom, which a media query does not see.
 */
function useCrowded(shell: RefObject<HTMLElement>, onChatRoute: boolean, railWidth: number): boolean {
  const dockWidth = useSideDockWidth();
  // The panels are still open behind another page: settings keeps its docked list of pages.
  const needed = onChatRoute && dockWidth > 0 ? railWidth + CHAT_MIN_PX + Math.min(dockWidth, SIDE_DEFAULT_PX) : 0;
  const [crowded, setCrowded] = useState(false);
  useLayoutEffect(() => {
    const element = shell.current;
    // A shell that is not laid out has no width, and is not a narrow one.
    const measure = () => setCrowded(element !== null && element.clientWidth > 0 && element.clientWidth < needed);
    measure();
    if (!element || needed === 0) return;
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', measure);
      return () => window.removeEventListener('resize', measure);
    }
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [shell, needed]);
  return crowded;
}

/** The field of the rail that has the keyboard. */
function typedInRail(railId: string): HTMLInputElement | null {
  const field = document.activeElement;
  return field instanceof HTMLInputElement && document.getElementById(railId)?.contains(field) ? field : null;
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
 * (per webview, in localStorage). On a narrow window, and beside a chat whose
 * side dock needs the room, it stops taking room and becomes a drawer over the
 * conversation instead, opened and closed with the same button and shortcut but
 * not remembered.
 */
export function AppShell() {
  useOrganizationChanges();
  const location = useLocation();
  const here = pathToRoute(location.pathname);
  const onChatRoute = here === Route.NEW_SESSION || here === Route.SESSION;
  const railId = useId();
  const [collapsed, setCollapsed] = useState(readRailCollapsed);
  // The docked rail's live width, reported by the rail (it is resizable).
  const [railWidth, setRailWidth] = useState(readRailWidth);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [waiting, setWaiting] = useState(false);
  const shellRef = useRef<HTMLDivElement>(null);
  const crowded = useCrowded(shellRef, onChatRoute, railWidth);
  const narrow = useNarrow() || crowded;

  // A drawer left open does not come back when the window is widened again.
  useEffect(() => {
    if (!narrow) setDrawerOpen(false);
  }, [narrow]);

  const railVisible = narrow ? drawerOpen : !collapsed;

  // The project list is requested the first time the rail is shown, not before:
  // a window that opens with the rail collapsed does not spend the request.
  const [everVisible, setEverVisible] = useState(railVisible);
  if (railVisible && !everVisible) setEverVisible(true);
  const projects = useProjectsList(everVisible, { withChatFolder: true });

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
  const railFocus = useMemo<RefObject<HTMLElement>>(
    () => ({ get current() { return typedInRail(railId) ?? document.getElementById(railId); } }),
    [railId],
  );
  // The side dock can open by itself (the agent wrote a document). A rail the user is typing in
  // stays then, as the open drawer, instead of going away under their hands.
  useLayoutEffect(() => {
    if (crowded && typedInRail(railId)) setDrawerOpen(true);
  }, [crowded, railId]);
  useInert(() => mainRef.current, drawerActive);
  // Escape is first for the field the user is typing in: it empties the search and gives up a
  // rename. The layer below leaves a prevented key alone, so this listener stands before it.
  useLayoutEffect(() => {
    if (!drawerActive) return;
    const onKey = (event: KeyboardEvent) => {
      const field = event.key === 'Escape' ? typedInRail(railId) : null;
      if (field && (field.value !== '' || !field.matches('[role="searchbox"], [type="search"]'))) event.preventDefault();
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [drawerActive, railId]);
  useDismissableLayer({ enabled: drawerActive, root: railRef, onClose: hideRail, modal: true, initialFocus: railFocus });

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
    // What is inside the rail is out of sight with it: a field that had the keyboard before the
    // drawer opened, and the rail's own toggle.
    const rail = document.getElementById(railId);
    const inSight = (element: Element) => railVisible || !rail?.contains(element);
    const active = document.activeElement;
    if (active && active !== document.body && inSight(active)) return;
    Array.from(document.querySelectorAll<HTMLElement>(`[aria-controls="${railId}"]`)).find(inSight)?.focus();
  }, [drawerActive, railId, railVisible]);

  const value = useMemo<AppShellValue>(
    () => ({ railVisible, narrow, toggleRail, showRail, hideRail, railId, projects }),
    [railVisible, narrow, toggleRail, showRail, hideRail, railId, projects],
  );
  const activity = useMemo<SessionActivityValue>(() => ({ waiting, setWaiting }), [waiting]);

  // The conversation draws its own header, which carries the toggle while the
  // rail is away. Every other screen gets a thin bar for it, except settings,
  // whose own header row carries the toggle (SettingsHeader).
  // The Teams page and the board draw their own header row too, like settings.
  const scene = useSceneTheme();
  const settingsRoute = isSettingsRoute(here) || isTeamsRoute(here) || isBoardRoute(here);

  return (
    <AppShellContext.Provider value={value}>
      <SessionActivityContext.Provider value={activity}>
        <div
          ref={shellRef}
          data-app-shell
          // The fixed-position pieces of the chat that anchor to the window's
          // start edge (the model picker) read this to stay clear of the rail.
          style={{ '--shell-rail-offset': railVisible && !narrow ? `${railWidth}px` : '0px' } as CSSProperties}
          // Clipped, not hidden: an `overflow: hidden` box can still be scrolled by script,
          // and a scrollIntoView or focus() deep inside once lifted the whole shell this way
          // (the composer at the top of the window, the rail cut off). `clip` never scrolls.
          className="relative flex h-full w-full overflow-clip bg-surface-base text-text-primary"
        >
          {/* The office draws a room of its own: the scene stands still behind it. */}
          {scene && <SceneBackground theme={scene.theme} motion={scene.motion && !here.startsWith('/office')} lowResource={scene.lowResource} />}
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
            <div ref={mainRef} data-shell-page={onChatRoute ? 'chat' : 'page'} className="relative flex min-w-0 flex-1 flex-col">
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
              {/* A newer AI Bridge while the rail, whose card offers it, is away or a drawer: on
                  every screen of the shell but the conversation, which offers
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
