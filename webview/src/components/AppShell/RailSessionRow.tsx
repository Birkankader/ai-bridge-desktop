import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent } from 'react';
import { SessionMetaDto } from '@/dto';
import { getRelativeTime } from '@/components/SessionList/utils';
import { useTranslation } from '@/i18n';
import { RailMenu, type RailMenuItem } from './RailMenu';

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
  /** Load the session in this window: exactly what picking it in the session dropdown does. */
  onSelect: () => void;
  onOpenInNewWindow: () => void;
  onRename: (title: string) => void;
  onDelete: () => void;
}

export const RAIL_STATUS_DOT: Record<'waiting' | 'running', string> = {
  waiting: 'bg-state-warning-fg',
  running: 'bg-accent-primary animate-pulse-subtle',
};

/**
 * One chat in the rail, on one line: the title, and at its far end a quiet word when
 * there is something to say (what it is doing, the folder it came from, an agent other
 * than the one a new chat would start on). A chat that
 * is doing nothing has no dot; when it was last touched is in its tooltip.
 *
 * Click loads it here; Ctrl/Cmd/Shift-click, a middle click or the row's menu
 * open it in a window of its own. The menu also renames and deletes, which the
 * session dropdown offered as hover icons. The state words are text, not only
 * the dot's colour.
 */
export function RailSessionRow({ session, current, status, originLabel, agentLabel, tabStop = true, onFocusRow, childToggle, onSelect, onOpenInNewWindow, onRename, onDelete }: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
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
    const box = moreRef.current?.getBoundingClientRect();
    setMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0 });
  };

  const items: RailMenuItem[] = [
    { id: 'window', label: t('rail.openInNewWindow'), onSelect: onOpenInNewWindow },
    { id: 'copy', label: t('rail.copyTitle'), onSelect: () => { void navigator.clipboard?.writeText(session.title); } },
    { id: 'rename', label: tc('sessionList.renameSession'), onSelect: startRename },
    { id: 'delete', label: tc('sessionList.deleteSession'), onSelect: onDelete, danger: true },
  ];

  const trailing = status === 'waiting'
    ? t('rail.waiting')
    : status === 'running'
      ? t('rail.running')
      : originLabel ?? agentLabel ?? null;
  const updated = session.updatedAt ? getRelativeTime(session.updatedAt) : null;

  const surface = current ? 'bg-surface-raised' : 'hover:bg-surface-hover';

  return (
    <li className="group relative" onContextMenu={handleContextMenu}>
      {isEditing ? (
        <div className={`flex h-7 items-center rounded-md px-2 ${surface}`}>
          <input
            ref={inputRef}
            type="text"
            value={draft}
            aria-label={tc('sessionList.renameSession')}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={onEditKeyDown}
            onBlur={commit}
            className="min-w-0 flex-1 border-b border-border-strong bg-transparent text-[1rem] text-text-primary outline-none"
          />
        </div>
      ) : (
        <>
          <button
            type="button"
            onClick={handleClick}
            onAuxClick={handleAuxClick}
            aria-current={current ? 'page' : undefined}
            title={[session.title, agentLabel, updated].filter(Boolean).join('\n')}
            data-rail-session={session.id}
            tabIndex={tabStop ? 0 : -1}
            onFocus={onFocusRow}
            className={`flex h-7 w-full items-center gap-2 rounded-md px-2 text-start text-[1rem] text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus group-hover:pe-7 group-focus-within:pe-7 ${childToggle ? 'ps-6' : ''} ${surface} ${current ? 'font-medium' : ''}`}
          >
            {status && <span aria-hidden="true" className={`h-1.5 w-1.5 shrink-0 rounded-full ${RAIL_STATUS_DOT[status]}`} />}
            <span className="min-w-0 flex-1 truncate">{session.title}</span>
            {trailing && (
              <span className={`max-w-[45%] shrink-0 truncate text-[0.923rem] font-normal group-hover:hidden group-focus-within:hidden ${status === 'waiting' ? 'text-state-warning-fg' : 'text-text-tertiary'}`}>
                {trailing}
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
              className="absolute start-0.5 top-0.5 grid h-6 w-5 place-items-center rounded-md text-text-tertiary hover:bg-surface-pressed hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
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
            tabIndex={tabStop ? 0 : -1}
            aria-label={t('rail.moreActions', { title: session.title })}
            className="absolute end-0.5 top-0.5 grid h-6 w-6 place-items-center rounded-md text-text-secondary opacity-0 hover:bg-surface-pressed hover:text-text-primary focus-visible:opacity-100 group-hover:opacity-100 group-focus-within:opacity-100 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true">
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
          onClose={() => setMenu(null)}
        />
      )}
    </li>
  );
}
