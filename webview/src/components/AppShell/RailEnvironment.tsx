import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode } from 'react';
import { ChevronRightIcon, EllipsisHorizontalIcon, FolderIcon, PlusIcon } from '@heroicons/react/24/outline';
import { WorkspaceGlyph } from '@/components/Workspaces/WorkspaceGlyph';
import { useTranslation } from '@/i18n';
import { workingDirName } from '@/shared';
import type { Environment } from './environments';
import { RailMenu, type RailMenuEntry } from './RailMenu';
import type { RailSessionStatus } from './RailSessionRow';

interface Props {
  environment: Environment;
  /** This window is in it. */
  current: boolean;
  expanded: boolean;
  /** The most a chat of it is doing, shown on the row so a closed environment still tells. */
  activity: RailSessionStatus;
  /** The row is the list's Tab stop; the others are reached with the arrow keys. */
  tabStop: boolean;
  onFocusRow: () => void;
  onToggle: () => void;
  onNewChat: () => void;
  onRename: (name: string) => void;
  /** The menu's items. `rename` starts editing the name in place, so the row supplies it. */
  menuItems: (startRename: () => void) => RailMenuEntry[];
  /** The chats. Drawn only while it is open, so a closed environment asks the backend for nothing. */
  children: ReactNode;
  /** What stays on screen while it is closed: the chat this window has open. */
  pinned?: ReactNode;
}

const ACTIVITY_CLASS: Record<'waiting' | 'running', string> = {
  waiting: 'bg-state-warning-fg',
  running: 'bg-accent-primary animate-pulse-subtle',
};

/**
 * One environment in the rail: a quiet heading with its name, and under it, while
 * it is open, its folders (when it has more than one) and its chats. A click opens
 * or closes it; the plus starts a chat there, and the menu holds the rest. Closing
 * the environment this window is in keeps the open chat's row, so the chat on screen
 * always has its place in the list.
 */
export function RailEnvironment({
  environment, current, expanded, activity, tabStop, onFocusRow, onToggle, onNewChat, onRename, menuItems, children, pinned,
}: Props) {
  const { t } = useTranslation('shell');
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [isEditing, setIsEditing] = useState(false);
  const [draft, setDraft] = useState(environment.name);
  const inputRef = useRef<HTMLInputElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  // Escape unmounts the input, which can fire a trailing blur: this keeps that from committing.
  const skipCommitRef = useRef(false);

  useEffect(() => {
    if (isEditing) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [isEditing]);

  const startRename = () => {
    setDraft(environment.name);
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
    if (trimmed !== environment.name) onRename(trimmed);
    setIsEditing(false);
  };
  const onEditKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      commit();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      skipCommitRef.current = true;
      setIsEditing(false);
    }
  };
  const onToggleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    const rtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const opens = event.key === (rtl ? 'ArrowLeft' : 'ArrowRight');
    const closes = event.key === (rtl ? 'ArrowRight' : 'ArrowLeft');
    if ((opens && !expanded) || (closes && expanded)) {
      event.preventDefault();
      onToggle();
    }
  };
  const handleContextMenu = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    setMenu({ x: event.clientX, y: event.clientY });
  };
  const openMenuFromButton = () => {
    const box = moreRef.current?.getBoundingClientRect();
    setMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0 });
  };

  const folders = [environment.mainProject, ...environment.linkedProjects];
  const several = folders.length > 1;
  const newChatLabel = t('rail.newChatIn', { name: environment.name });
  const actionClass = 'rail-touch-action grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[6px] text-text-secondary opacity-0 hover:bg-surface-pressed hover:text-text-primary focus-visible:opacity-100 group-hover/env:opacity-100 group-focus-within/env:opacity-100 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

  return (
    <section aria-label={environment.name} data-rail-environment-key={environment.key}>
      <div className="group/env flex h-[32px] items-center gap-0.5 rounded-[8px] hover:bg-surface-hover" onContextMenu={handleContextMenu}>
        {isEditing ? (
          <input
            ref={inputRef}
            type="text"
            value={draft}
            aria-label={t('rail.renameEnvironment', { name: environment.name })}
            placeholder={workingDirName(environment.mainProject)}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={onEditKeyDown}
            onBlur={commit}
            className="mx-2.5 min-w-0 flex-1 border-b border-border-strong bg-transparent text-[1.0769rem] font-medium text-text-primary outline-none"
          />
        ) : (
          <button
            type="button"
            data-rail-environment
            aria-expanded={expanded}
            aria-current={current ? 'true' : undefined}
            tabIndex={tabStop ? 0 : -1}
            title={folders.join('\n')}
            onClick={onToggle}
            onFocus={onFocusRow}
            onKeyDown={onToggleKeyDown}
            className={`flex h-full min-w-0 flex-1 items-center gap-2 rounded-[8px] ps-2.5 text-start text-[1.0769rem] focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus ${current ? 'font-semibold text-text-primary' : 'font-medium text-text-secondary'}`}
          >
            {several
              ? <WorkspaceGlyph size={16} projectCount={folders.length} />
              : <FolderIcon width={16} height={16} aria-hidden="true" className="shrink-0 text-text-tertiary" />}
            <span className="truncate">{environment.name}</span>
            <ChevronRightIcon width={12} height={12} strokeWidth={2.2} aria-hidden="true" className={`shrink-0 text-text-tertiary transition-transform rtl:-scale-x-100 ${expanded ? 'rotate-90' : ''}`} />
            {activity && (
              <span
                role="img"
                aria-label={t(activity === 'waiting' ? 'rail.waiting' : 'rail.running')}
                className={`h-[8px] w-[8px] shrink-0 rounded-full ${ACTIVITY_CLASS[activity]}`}
              />
            )}
          </button>
        )}
        {!isEditing && (
          <>
            <button type="button" onClick={onNewChat} tabIndex={tabStop ? 0 : -1} aria-label={newChatLabel} title={newChatLabel} className={actionClass}>
              <PlusIcon width={16} height={16} aria-hidden="true" />
            </button>
            <button ref={moreRef} type="button" onClick={openMenuFromButton} aria-haspopup="menu" tabIndex={tabStop ? 0 : -1} aria-label={t('rail.moreActions', { title: environment.name })} className={`${actionClass} me-1`}>
              <EllipsisHorizontalIcon width={16} height={16} aria-hidden="true" />
            </button>
          </>
        )}
      </div>
      {expanded && (
        <div className="mt-0.5 flex flex-col gap-0.5 pb-2">
          {several && (
            <p className="truncate px-2.5 pb-1 text-[0.923rem] text-text-tertiary" title={folders.join('\n')}>
              {folders.map(workingDirName).join(' · ')}
            </p>
          )}
          {children}
        </div>
      )}
      {!expanded && pinned && (
        <div className="mt-0.5 flex flex-col gap-0.5 pb-2">{pinned}</div>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          label={environment.name}
          items={menuItems(startRename)}
          trigger={moreRef}
          onClose={() => setMenu(null)}
        />
      )}
    </section>
  );
}
