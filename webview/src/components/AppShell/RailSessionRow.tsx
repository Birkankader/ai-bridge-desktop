import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type RefObject } from 'react';
import { SessionMetaDto } from '@/dto';
import { getRelativeTime } from '@/components/SessionList/utils';
import { useTranslation } from '@/i18n';
import { HARNESS_LABELS } from '@/shared';
import { prefetchOnRest } from '@/hooks/chatStream/transcripts';
import { useLedgerView } from '@/hooks/useLedgerView';
import { RailMenu, type RailMenuItem } from './RailMenu';
import { RailStatusMark } from './RailStatusMark';

/** What the session is doing for the user right now, when it is more than idle. */
export type RailSessionStatus = 'waiting' | 'running' | null;

interface Props {
  session: SessionMetaDto;
  current: boolean;
  status: RailSessionStatus;
  /** The project the row came from, when the list spans several (nested directories are included). */
  originLabel?: string;
  /** The agent this chat stays on, when a new chat would start on another one. */
  agentLabel?: string;
  /** This row is the list's one Tab stop; the others are reached with the arrow keys (roving tabindex). */
  tabStop?: boolean;
  /** The row took focus: the list makes it the Tab stop. */
  onFocusRow?: () => void;
  /** The chevron of a chat that has child chats. */
  childToggle?: { open: boolean; label: string; onToggle: () => void };
  /** Something happened here since the user last had it on screen. */
  unread?: boolean;
  /** The user pinned it: it stays on top of its environment. */
  pinned?: boolean;
  /** The row stands under a heading that says it is pinned: no mark on the row itself. */
  inPinnedGroup?: boolean;
  /** Left out, the row offers no pin (a list that keeps no marks). */
  onTogglePin?: () => void;
  /** The user archived it. The rail lists such a chat only while it is open, at work, or searched for. */
  archived?: boolean;
  /** Left out, the row offers no archive (a list that keeps no marks). */
  onToggleArchive?: () => void;
  /** Load the session in this window: exactly what picking it in the session dropdown does. */
  onSelect: () => void;
  onOpenInNewWindow: () => void;
  onRename: (title: string) => void;
  onDelete: () => void;
}

/** Two letters for an agent's name, drawn as a small tag; the full name is read out and in the tooltip. */
const AGENT_TAGS: Record<string, string> = {
  [HARNESS_LABELS.native]: 'AB',
  [HARNESS_LABELS.claude]: 'CC',
  [HARNESS_LABELS.opencode]: 'OC',
  [HARNESS_LABELS.deepseek]: 'DS',
  [HARNESS_LABELS.codex]: 'CX',
};

export function agentTag(label: string): string {
  return AGENT_TAGS[label] ?? label.slice(0, 2).toUpperCase();
}

/**
 * One chat in the rail, on one line: the title, and at its far end a quiet word when
 * there is something to say (what it is doing, the folder it came from, an agent other
 * than the one a new chat would start on). A chat that
 * is doing nothing has no dot; when it was last touched is in its tooltip.
 *
 * Click loads it here; Ctrl/Cmd/Shift-click, a middle click or the row's menu
 * open it in a window of its own. The menu also pins, renames and deletes, which the
 * session dropdown offered as hover icons. The state words are text, not only
 * the dot's colour. A chat with news since the user last looked has a steady dot
 * until it is opened; what it is doing right now takes that place first.
 */
export function RailSessionRow({ session, current, status, originLabel, agentLabel, tabStop = true, onFocusRow, childToggle, unread = false, pinned = false, inPinnedGroup = false, onTogglePin, archived = false, onToggleArchive, onSelect, onOpenInNewWindow, onRename, onDelete }: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const ledger = useLedgerView();
  // With the button that opened it. A menu asked for on the row itself gives the focus back to where it was.
  const [menu, setMenu] = useState<{ x: number; y: number; trigger?: RefObject<HTMLElement> } | null>(null);
  const [isEditing, setIsEditing] = useState(false);
  const [draft, setDraft] = useState(session.title);
  const inputRef = useRef<HTMLInputElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  // Escape cancels editing by unmounting the input, which can fire a trailing
  // blur. This tells the blur handler not to commit in that case.
  const skipCommitRef = useRef(false);

  useEffect(() => {
    if (isEditing) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [isEditing]);

  const startRename = () => {
    setDraft(session.title);
    skipCommitRef.current = false;
    setIsEditing(true);
  };
  const commit = () => {
    if (skipCommitRef.current) {
      skipCommitRef.current = false;
      setIsEditing(false);
      return;
    }
    const trimmed = draft.trim();
    if (trimmed && trimmed !== session.title) onRename(trimmed);
    setIsEditing(false);
  };
  const onEditKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      commit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      skipCommitRef.current = true;
      setIsEditing(false);
    }
  };

  const handleClick = (e: MouseEvent<HTMLButtonElement>) => {
    if (e.ctrlKey || e.metaKey || e.shiftKey) onOpenInNewWindow();
    else onSelect();
  };
  const handleAuxClick = (e: MouseEvent<HTMLButtonElement>) => {
    if (e.button !== 1) return;
    e.preventDefault();
    onOpenInNewWindow();
  };
  const handleContextMenu = (e: MouseEvent<HTMLElement>) => {
    // Keeps the app-wide context menu (text editing commands) from opening too.
    e.preventDefault();
    setMenu({ x: e.clientX, y: e.clientY });
  };
  const openMenuFromButton = () => {
    if (menu) {
      setMenu(null);
      return;
    }
    const box = moreRef.current?.getBoundingClientRect();
    setMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, trigger: moreRef });
  };

  const items: RailMenuItem[] = [
    { id: 'window', label: t('rail.openInNewWindow'), onSelect: onOpenInNewWindow },
    // An archived chat is not pinned: the pin would do nothing while the rail hides it.
    ...(onTogglePin && !archived ? [{ id: 'pin', label: t(pinned ? 'rail.unpinChat' : 'rail.pinChat'), onSelect: onTogglePin }] : []),
    ...(onToggleArchive ? [{ id: 'archive', label: t(archived ? 'rail.unarchiveChat' : 'rail.archiveChat'), onSelect: onToggleArchive }] : []),
    { id: 'copy', label: t('rail.copyTitle'), onSelect: () => { void navigator.clipboard?.writeText(session.title); } },
    { id: 'rename', label: tc('sessionList.renameSession'), onSelect: startRename },
    { id: 'delete', label: tc('sessionList.deleteSession'), onSelect: onDelete, danger: true },
  ];

  const trailing = status === 'waiting'
    ? t('rail.waiting')
    : status === 'running'
      ? t('rail.running')
      : originLabel ?? null;
  const updated = session.updatedAt ? getRelativeTime(session.updatedAt) : null;

  const surface = current ? 'bg-surface-pressed' : 'hover:bg-surface-hover';
  const buttonHover = current ? 'hover:bg-surface-hover' : 'hover:bg-surface-pressed';
  const showUnread = unread && !current && !status;
  // A chat that is open, at work or has news reads in full; the rest step back, so the
  // eye finds those first.
  const titleTone = current
    ? 'font-medium text-text-primary'
    : showUnread
      ? 'font-semibold text-text-primary'
      : status
        ? 'text-text-primary'
        : 'text-text-secondary';
  const trailingTone = status === 'waiting'
    ? 'font-medium text-state-warning-fg'
    : status === 'running'
      ? 'font-medium text-accent-primary'
      : 'text-text-tertiary';

  return (
    <li className="group relative" onContextMenu={handleContextMenu}>
      {isEditing ? (
        <div className={`flex h-[32px] items-center rounded-[8px] px-2.5 ${surface}`}>
          <input
            ref={inputRef}
            type="text"
            value={draft}
            aria-label={tc('sessionList.renameSession')}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onEditKeyDown}
            onBlur={commit}
            className="min-w-0 flex-1 border-b border-border-strong bg-transparent text-title text-text-primary outline-none"
          />
        </div>
      ) : (
        <>
          <button
            type="button"
            onClick={handleClick}
            onAuxClick={handleAuxClick}
            {...(current ? undefined : prefetchOnRest(session.id, session.sessionDir))}
            aria-current={current ? 'page' : undefined}
            title={[session.title, originLabel && session.sessionDir, agentLabel, showUnread && t('rail.unread'), updated].filter(Boolean).join('\n')}
            data-rail-session={session.id}
            tabIndex={tabStop ? 0 : -1}
            onFocus={onFocusRow}
            className={`relative flex h-[32px] w-full items-center gap-2 rounded-[8px] pe-2 text-start text-title focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus group-hover:pe-9 group-focus-within:pe-9 ${childToggle ? 'ps-8' : 'ps-2.5'} ${surface} ${titleTone}`}
          >
            {current && <span aria-hidden="true" data-rail-current-bar className="absolute inset-y-[7px] start-0 w-[3px] rounded-full bg-accent-primary" />}
            {status && <RailStatusMark status={status} />}
            {showUnread && (
              <span data-rail-unread className="h-[7px] w-[7px] shrink-0 rounded-full bg-text-primary">
                <span className="sr-only">{t('rail.unread')}</span>
              </span>
            )}
            <span className="min-w-0 flex-1 truncate">{session.title}</span>
            {pinned && !inPinnedGroup && (
              <svg data-rail-pinned role="img" aria-label={t('rail.pinned')} width="12" height="12" viewBox="0 0 16 16" fill="currentColor" className="shrink-0 text-text-tertiary group-hover:hidden group-focus-within:hidden">
                <path d="M9.8 1.2a.75.75 0 0 0-1.2.2L6.9 4.8 3.6 5.9a.75.75 0 0 0-.3 1.24L5.9 9.7l-3.6 3.6a.5.5 0 0 0 .7.7l3.6-3.6 2.56 2.6a.75.75 0 0 0 1.24-.3l1.1-3.3 3.4-1.7a.75.75 0 0 0 .2-1.2z" />
              </svg>
            )}
            {archived && (
              <svg data-rail-archived role="img" aria-label={t('rail.archived')} width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" className="shrink-0 text-text-tertiary group-hover:hidden group-focus-within:hidden">
                <rect x="1.75" y="2.5" width="12.5" height="3" rx="0.75" />
                <path d="M2.75 5.5v6.75a1 1 0 0 0 1 1h8.5a1 1 0 0 0 1-1V5.5M6.5 8.5h3" />
              </svg>
            )}
            {trailing && (
              <span data-rail-origin={status ? undefined : ''} className={`max-w-[45%] shrink-0 truncate text-label group-hover:hidden group-focus-within:hidden ${trailingTone}`}>
                {trailing}
              </span>
            )}
            {/* The ledger sets when it was last touched at the end of a quiet row, as its record's
                coordinate; the classic rail keeps it in the tooltip. */}
            {ledger && !trailing && updated && (
              <span data-rail-meta aria-hidden="true" className="shrink-0 group-hover:hidden group-focus-within:hidden">
                {updated}
              </span>
            )}
            {agentLabel && (
              <span data-rail-agent className="shrink-0 group-hover:hidden group-focus-within:hidden">
                <span aria-hidden="true" className="block rounded-[4px] border border-border-default px-1 font-mono text-caption font-medium leading-[14px] text-text-tertiary">
                  {agentTag(agentLabel)}
                </span>
                <span className="sr-only">{agentLabel}</span>
              </span>
            )}
          </button>
          {childToggle && (
            <button
              type="button"
              onClick={childToggle.onToggle}
              aria-expanded={childToggle.open}
              aria-label={childToggle.label}
              title={childToggle.label}
              tabIndex={tabStop ? 0 : -1}
              data-rail-child-toggle
              className={`absolute start-1 top-[3px] grid h-[26px] w-6 place-items-center rounded-[6px] text-text-tertiary ${buttonHover} hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus`}
            >
              <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true" className={`rtl:-scale-x-100 transition-transform ${childToggle.open ? 'rotate-90' : ''}`}>
                <path d="M3.5 1.5 7 5 3.5 8.5" />
              </svg>
            </button>
          )}
          <button
            ref={moreRef}
            type="button"
            onClick={openMenuFromButton}
            aria-haspopup="menu"
            aria-expanded={menu !== null}
            tabIndex={tabStop ? 0 : -1}
            aria-label={t('rail.moreActions', { title: session.title })}
            className={`rail-touch-action absolute end-1 top-[3px] grid h-[26px] w-[26px] place-items-center rounded-[6px] text-text-secondary opacity-0 ${buttonHover} hover:text-text-primary focus-visible:opacity-100 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus`}
          >
            <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
              <circle cx="3.5" cy="8" r="1.2" />
              <circle cx="8" cy="8" r="1.2" />
              <circle cx="12.5" cy="8" r="1.2" />
            </svg>
          </button>
        </>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          label={session.title}
          items={items}
          trigger={menu.trigger}
          onClose={() => setMenu(null)}
        />
      )}
    </li>
  );
}
