import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import { ChatBubbleLeftIcon, ChevronDownIcon, PlusIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { useAppShell, useSessionActivity } from '@/components/AppShell/AppShellContext';
import { ProjectTile } from '@/components/AppShell/RailEnvironment';
import { RailMenu } from '@/components/AppShell/RailMenu';
import { knownChatDir } from '@/components/AppShell/RailModeSwitch';
import { RailStatusMark, type RailStatus } from '@/components/AppShell/RailStatusMark';
import {
  adoptOpenChats, closeChats, moveChat, noteWorking, retitleChats, showChat, useOpenChats,
} from '@/components/AppShell/openChats';
import { NEW_CHAT_EVENT } from '@/components/AppShell/railState';
import type { RunningSession } from '@/components/AppShell/useRunningSessions';
import { useSessionMarks } from '@/components/AppShell/useSessionMarks';
import { topLayerDepth } from '@/components/Dialog';
import { tabAfterKey } from '@/components/Tabs';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { prefetchOnRest } from '@/hooks/chatStream/transcripts';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { readWorkspaceFromUrl } from '@/contexts/workspaceParam';
import { useElementWidth } from '@/hooks/useElementWidth';
import { useTabsReadAhead } from './useTabsReadAhead';
import { displayNameOf } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { sessionToPath } from '@/router/routes';
import { MessageType, isSameWorkingDir, workingDirName } from '@/shared';
import { shortcutMatches, useShortcutLabel } from '@/shortcuts/registry';
import { isTerminalTarget } from '@/utils/browserGuard';

/** The narrowest a tab gets, with the gap after it. The rest of the row goes into the "+N" menu. */
const TAB_MIN = 112;
/** The new chat button, the "+N" button and a piece of the row that still drags the window. */
const ROW_REST = 32 + 58 + 40;
/** How far a press moves before it carries the tab instead of choosing it. */
const DRAG_PX = 6;
/** The tab of a chat that has not started, so it has no id yet. */
const UNSTARTED = '';

interface Props {
  /** The title of the chat on screen as its lists know it; empty while none does. */
  title: string;
  running: ReadonlyMap<string, RunningSession>;
  /** What the row shows where two tabs have no room: the chat's title and where it is. */
  children: ReactNode;
}

interface ShownTab {
  id: string;
  title: string;
  hint: string;
  /** The folder of its project; null for a chat without one. */
  dir: string | null;
  project: string;
  status: RailStatus | null;
  unread: boolean;
}

/** The tabs that fit, the chat on screen always among them, in the order they stand in. */
export function fittingTabs<T extends { id: string }>(tabs: readonly T[], room: number, current: string): readonly T[] {
  if (tabs.length <= room) return tabs;
  const first = tabs.slice(0, room);
  if (first.some((tab) => tab.id === current)) return first;
  return [...first.slice(0, -1), ...tabs.filter((tab) => tab.id === current)];
}

/**
 * The chats open in this window as a browser's tabs: always there, the chat on screen in the tab
 * that is one with the page below. A tab has its project's tile, in its place the mark of a chat
 * that waits or works, and can be carried to another place in the row. Closing one only takes it
 * off the row: the chat, and what it is doing, goes on in the rail. Where not even two tabs have
 * room (a phone), the title stays ([children]).
 */
export function ChatTabs({ title, running, children }: Props) {
  const { t } = useTranslation('shell');
  const { sessions, currentSessionId } = useSessionContext();
  const { isStreaming } = useChatStreamContext();
  const { waiting } = useSessionActivity();
  const settings = useSettingsOrNull();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const subscribe = useBridgeContextOrNull()?.subscribe;
  const marks = useSessionMarks();
  const { projects: { projects, projectMeta } } = useAppShell();
  const navigate = useNavigate();
  const { pathname, search } = useLocation();
  const tabs = useOpenChats();
  const row = useRef<HTMLDivElement>(null);
  const width = useElementWidth(row);
  const list = useRef<HTMLDivElement>(null);
  const more = useRef<HTMLButtonElement>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; of: string } | null>(null);
  const [rest, setRest] = useState<{ x: number; y: number } | null>(null);
  const newChatKey = useShortcutLabel('new-chat');
  const closeKey = useShortcutLabel('close-tab');

  useEffect(() => { void adoptOpenChats(currentSessionId); }, [currentSessionId]);
  useEffect(() => {
    // While the window moves, the address is that of the next chat a moment before the session is.
    if (!currentSessionId || pathname !== sessionToPath(currentSessionId)) return;
    const query = new URLSearchParams(search);
    const workingDir = query.get('workingDir') ?? workingDirectory;
    if (!workingDir) return;
    // The tab leads back to the chat's own place, whichever place the window is in by then.
    query.set('workingDir', workingDir);
    showChat({
      id: currentSessionId,
      title,
      workingDir,
      workspace: readWorkspaceFromUrl() ?? undefined,
      href: `${pathname}?${query}`,
    });
  }, [currentSessionId, title, workingDirectory, pathname, search]);
  useEffect(() => {
    retitleChats((id) => sessions?.find((session) => session.id === id)?.title);
  }, [sessions]);
  useEffect(() => {
    noteWorking(new Set(running.keys()), currentSessionId);
  }, [running, currentSessionId]);
  useEffect(() => subscribe?.(MessageType.SESSIONS_UPDATED, (message) => {
    const { action, session } = (message.payload ?? {}) as { action?: string; session?: { sessionId?: string; title?: string } };
    if (!session?.sessionId) return;
    if (action === 'delete') closeChats([session.sessionId]);
    else if (session.title) retitleChats((id) => (id === session.sessionId ? session.title : undefined));
  }), [subscribe]);

  useTabsReadAhead(tabs, currentSessionId);

  const chatDir = settings?.chatWithoutFolder === true ? workingDirectory : settings?.chatDir ?? knownChatDir();
  /** Where a chat is, for its tile and its tooltip. */
  const placeOf = (dir: string | null, workspace?: string): Pick<ShownTab, 'dir' | 'project'> => {
    if (dir === null || (!workspace && chatDir !== null && isSameWorkingDir(dir, chatDir))) return { dir: null, project: '' };
    const known = projects.find((project) => isSameWorkingDir(project.path, dir));
    return { dir, project: known ? displayNameOf(known, projectMeta) : workingDirName(dir) };
  };

  const current = currentSessionId ?? UNSTARTED;
  const shown: ShownTab[] = tabs.map((tab) => {
    const onScreen = tab.id === current;
    const own: RailStatus | null = onScreen ? (waiting ? 'waiting' : isStreaming ? 'running' : null) : null;
    const listedAt = sessions?.find((session) => session.id === tab.id)?.updatedAt?.getTime() ?? 0;
    const newest = Math.max(tab.finishedAt ?? 0, listedAt);
    const place = placeOf(tab.workingDir, tab.workspace);
    return {
      ...place,
      id: tab.id,
      title: tab.title || t('header.newChat'),
      hint: [tab.title || t('header.newChat'), place.project].filter(Boolean).join('\n'),
      status: own ?? running.get(tab.id)?.status ?? null,
      unread: !onScreen && newest > 0 && marks.isUnread(tab.id, new Date(newest)),
    };
  });
  if (currentSessionId === null) {
    shown.push({ id: UNSTARTED, title: t('header.newChat'), hint: t('header.newChat'), status: null, unread: false, ...placeOf(workingDirectory, readWorkspaceFromUrl() ?? undefined) });
  }
  // A row that is not laid out (a test) has room for all of them.
  const room = width > 0 ? Math.floor((width - ROW_REST) / TAB_MIN) : Infinity;
  const asTabs = room >= 2 && shown.some((tab) => tab.id === current);

  const hrefOf = (id: string) => tabs.find((tab) => tab.id === id)?.href;
  const open = (id: string) => {
    const href = hrefOf(id);
    if (href && id !== current) navigate(href);
  };
  const newChat = () => window.dispatchEvent(new CustomEvent(NEW_CHAT_EVENT, { detail: { handled: false } }));
  const close = (ids: readonly string[]) => {
    if (ids.includes(current)) {
      const at = shown.findIndex((tab) => tab.id === current);
      const next = shown.slice(at + 1).concat(shown.slice(0, at).reverse()).find((tab) => !ids.includes(tab.id));
      if (next) open(next.id);
      else newChat();
    }
    closeChats(ids);
  };

  // The keys of a browser's tabs. Ctrl+W is the shell's own in the terminal panel.
  const onTabKey = (event: globalThis.KeyboardEvent) => {
    const step = shortcutMatches('next-tab', event) ? 1 : shortcutMatches('previous-tab', event) ? -1 : 0;
    const closing = step === 0 && shortcutMatches('close-tab', event);
    if ((step === 0 && !closing) || topLayerDepth() > 0 || (closing && isTerminalTarget(event.target))) return;
    event.preventDefault();
    event.stopPropagation();
    if (closing) {
      if (current !== UNSTARTED || shown.length > 1) close([current]);
      return;
    }
    const at = shown.findIndex((tab) => tab.id === current);
    open(shown[(at + step + shown.length) % shown.length].id);
  };
  const onTabKeyRef = useRef(onTabKey);
  onTabKeyRef.current = onTabKey;
  useEffect(() => {
    const listener = (event: globalThis.KeyboardEvent) => onTabKeyRef.current(event);
    window.addEventListener('keydown', listener, true);
    return () => window.removeEventListener('keydown', listener, true);
  }, []);

  // Carrying a tab: past a few pixels the press is no click, and the tab takes the place it is over.
  const press = useRef<{ id: string; x: number } | null>(null);
  const [carried, setCarried] = useState<string | null>(null);
  const onPointerDown = (event: PointerEvent<HTMLElement>, id: string) => {
    if (event.button === 0 && id !== UNSTARTED) press.current = { id, x: event.clientX };
  };
  const onPointerMove = (event: PointerEvent<HTMLElement>) => {
    if (!press.current) return;
    if (carried === null) {
      if (Math.abs(event.clientX - press.current.x) < DRAG_PX) return;
      // With the pointer captured, the release is no click on the tab's buttons.
      event.currentTarget.setPointerCapture?.(event.pointerId);
      setCarried(press.current.id);
    }
    const over = Array.from(list.current?.children ?? []).find((tab) => {
      const box = tab.getBoundingClientRect();
      return event.clientX >= box.left && event.clientX < box.right;
    });
    const target = over?.getAttribute('data-chat-tab');
    if (target) moveChat(press.current.id, target);
  };
  const onPointerEnd = () => {
    press.current = null;
    setCarried(null);
  };

  if (!asTabs) {
    return <div ref={row} className="flex min-w-0 flex-1 items-center justify-start gap-2.5">{children}</div>;
  }

  const visible = fittingTabs(shown, room, current);
  const hidden = shown.filter((tab) => !visible.includes(tab));
  const markOf = (tab: ShownTab) => (
    <>
      {tab.status ? <RailStatusMark status={tab.status} label={t(`rail.${tab.status}`)} />
        : tab.dir !== null ? <ProjectTile name={tab.project} dir={tab.dir} className="h-4 w-4 rounded-[5px] text-3xs" />
        : <ChatBubbleLeftIcon className="h-4 w-4 shrink-0" aria-hidden="true" />}
      {!tab.status && tab.unread && <span role="img" aria-label={t('rail.unread')} data-tab-unread className="h-[7px] w-[7px] shrink-0 rounded-full bg-accent-primary" />}
    </>
  );
  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>, id: string) => {
    if (event.key === 'Delete') {
      event.preventDefault();
      close([id]);
      return;
    }
    const at = visible.findIndex((tab) => tab.id === id);
    const next = tabAfterKey(event.key, at, visible.length, getComputedStyle(event.currentTarget).direction === 'rtl');
    if (next === null) return;
    event.preventDefault();
    list.current?.querySelectorAll<HTMLElement>('[role="tab"]')[next]?.focus();
  };
  const onContextMenu = (event: MouseEvent, id: string) => {
    // Keeps the app-wide menu of text commands from opening too.
    event.preventDefault();
    setMenu({ x: event.clientX, y: event.clientY, of: id });
  };
  const openRest = () => {
    const box = more.current?.getBoundingClientRect();
    setRest(rest || !box ? null : { x: box.left, y: box.bottom + 4 });
  };

  return (
    <div ref={row} data-chat-tabs className="flex h-full min-w-0 flex-1 items-end">
      <h1 className="sr-only">{shown.find((tab) => tab.id === current)?.title}</h1>
      <div ref={list} role="tablist" aria-label={t('tabs.label')} className="flex min-w-0 items-end">
        {visible.map((tab) => {
          const selected = tab.id === current;
          return (
            <div
              key={tab.id}
              role="presentation"
              data-no-window-drag
              data-chat-tab={tab.id}
              data-selected={selected || undefined}
              data-carried={carried === tab.id || undefined}
              {...(selected ? undefined : prefetchOnRest(tab.id, tabs.find((open) => open.id === tab.id)?.workingDir))}
              onContextMenu={(event) => onContextMenu(event, tab.id)}
              onPointerDown={(event) => onPointerDown(event, tab.id)}
              onPointerMove={onPointerMove}
              onPointerUp={onPointerEnd}
              onPointerCancel={onPointerEnd}
              // The middle button would start the web view's own scrolling.
              onMouseDown={(event) => { if (event.button === 1) event.preventDefault(); }}
              onAuxClick={(event) => { if (event.button === 1) close([tab.id]); }}
              className={`chat-tab group/tab ${selected ? 'text-text-primary' : 'text-text-secondary hover:text-text-primary'}`}
            >
              <button
                type="button"
                role="tab"
                aria-selected={selected}
                tabIndex={selected ? 0 : -1}
                title={tab.hint}
                onClick={() => open(tab.id)}
                onKeyDown={(event) => onKeyDown(event, tab.id)}
                className={`flex h-full min-w-0 flex-1 items-center gap-2 rounded-[8px] ps-3 pe-8 text-start text-sm focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${selected ? 'font-medium' : ''}`}
              >
                {markOf(tab)}
                <span className={`min-w-0 flex-1 truncate ${tab.unread ? 'font-semibold text-text-primary' : ''}`}>{tab.title}</span>
              </button>
              {/* Not a stop of the Tab key: Delete closes the tab that has the focus. */}
              <button
                type="button"
                tabIndex={-1}
                hidden={tab.id === UNSTARTED && shown.length === 1}
                aria-label={t('tabs.closeNamed', { title: tab.title })}
                title={`${t('tabs.close')} (${closeKey})`}
                onClick={() => close([tab.id])}
                className="absolute end-2 grid h-5 w-5 place-items-center rounded-full text-text-secondary hover:bg-surface-pressed hover:text-text-primary"
              >
                <XMarkIcon className="h-3.5 w-3.5" aria-hidden="true" />
              </button>
            </div>
          );
        })}
      </div>
      {hidden.length > 0 && (
        <button
          ref={more}
          type="button"
          data-no-window-drag
          aria-haspopup="menu"
          aria-expanded={rest !== null}
          aria-label={t('tabs.more', { count: hidden.length })}
          title={t('tabs.more', { count: hidden.length })}
          onClick={openRest}
          className="mb-1.5 ms-1 flex h-7 shrink-0 items-center gap-1 rounded-[7px] px-2 text-caption text-text-secondary hover:bg-surface-hover hover:text-text-primary"
        >
          {hidden.some((tab) => tab.status === 'waiting') && <RailStatusMark status="waiting" className="me-1" />}
          +{hidden.length}
          <ChevronDownIcon className="h-3 w-3" aria-hidden="true" />
        </button>
      )}
      <button
        type="button"
        data-no-window-drag
        aria-label={t('rail.newChat')}
        title={`${t('rail.newChat')} (${newChatKey})`}
        onClick={newChat}
        className="mb-1.5 ms-1 grid h-7 w-7 shrink-0 place-items-center rounded-full text-text-secondary hover:bg-surface-hover hover:text-text-primary"
      >
        <PlusIcon className="h-4 w-4" aria-hidden="true" />
      </button>
      {rest && (
        <RailMenu
          x={rest.x}
          y={rest.y}
          label={t('tabs.more', { count: hidden.length })}
          trigger={more}
          onClose={() => setRest(null)}
          items={hidden.map((tab) => ({
            id: tab.id,
            label: tab.title,
            icon: markOf(tab),
            onSelect: () => open(tab.id),
          }))}
        />
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          label={t('tabs.menu')}
          onClose={() => setMenu(null)}
          items={[
            { id: 'close', label: t('tabs.close'), onSelect: () => close([menu.of]) },
            {
              id: 'close-others',
              label: t('tabs.closeOthers'),
              onSelect: () => {
                open(menu.of);
                closeChats(shown.filter((tab) => tab.id !== menu.of).map((tab) => tab.id));
              },
            },
          ]}
        />
      )}
    </div>
  );
}
