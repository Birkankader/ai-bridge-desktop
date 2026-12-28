import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type ReactNode, type RefObject } from 'react';
import { ChevronRightIcon, EllipsisHorizontalIcon, ChatBubbleLeftEllipsisIcon } from '@heroicons/react/24/outline';
import { IDENTITY_TILE_CLASS } from '@/components/Identity/identityLook';
import { useTranslation } from '@/i18n';
import { IDENTITY_COLORS, workingDirName } from '@/shared';
import type { Environment } from './environments';
import { RailMenu, type RailMenuEntry } from './RailMenu';
import type { RailSessionStatus } from './RailSessionRow';
import { RailStatusMark } from './RailStatusMark';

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
  /** Words that tell it from another environment of the same name (the folder above it). */
  nameHint?: string;
}

function hashOf(text: string): number {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index += 1) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash >>> 0;
}

/** One or two letters of a name: the first of its first two words ("acme-app-map" is KA). */
export function environmentInitials(name: string): string {
  const words = name.split(/[\s._-]+/u).filter(Boolean);
  const letters = words.slice(0, 2).map((word) => Array.from(word)[0] ?? '').join('');
  return (letters || Array.from(name)[0] || '?').toUpperCase();
}

/**
 * The face of an environment: its initials on a tile whose colour comes from its main
 * folder, so two environments with like names still look different at a glance and one
 * keeps its colour across renames. The letters are drawn by CSS, so the heading's text
 * stays its name alone.
 */
function EnvironmentTile({ environment, several }: { environment: Environment; several: boolean }) {
  return (
    <ProjectTile
      name={environment.name}
      dir={environment.mainProject}
      className={`h-[20px] w-[20px] rounded-[6px] text-caption ${several ? 'shadow-[2px_-2px_0_0_rgb(var(--border-default-rgb))]' : ''}`}
    />
  );
}

/** The tile alone, for wherever a project is shown by its face (a chat's tab too). */
export function ProjectTile({ name, dir, className }: { name: string; dir: string; className: string }) {
  const color = IDENTITY_COLORS[hashOf(dir.toLowerCase()) % IDENTITY_COLORS.length];
  return (
    <span
      aria-hidden="true"
      data-rail-environment-tile={color}
      data-initials={environmentInitials(name)}
      className={`relative grid shrink-0 place-items-center font-bold leading-none tracking-[0.02em] before:content-[attr(data-initials)] ${IDENTITY_TILE_CLASS[color]} ${className}`}
    />
  );
}

/**
 * The chats hang from the tile on a line, so it is plain which project a chat is in; the line of
 * the environment this window is in takes the accent.
 */
const chatsClass = (current: boolean) => (
  `ms-[19px] mt-0.5 flex flex-col gap-0.5 border-s ps-1.5 pb-1 ${current ? 'border-accent-primary/45' : 'border-border-default'}`
);

/** An environment in a search of every project: its name over the chats that matched, with nothing to open or close. */
export function RailEnvironmentMatches({ environment, current, nameHint, children }: Pick<Props, 'environment' | 'current' | 'nameHint' | 'children'>) {
  const folders = [environment.mainProject, ...environment.linkedProjects];
  return (
    <section aria-label={environment.name} data-rail-matches-in={environment.key} className="mt-1.5">
      <h3 title={folders.join('\n')} className="flex h-[34px] items-center gap-1.5 px-2.5 text-title font-semibold text-text-secondary">
        <EnvironmentTile environment={environment} several={folders.length > 1} />
        <span className="truncate">{environment.name}</span>
        {nameHint && <span className="max-w-[45%] shrink-0 truncate text-label font-normal text-text-tertiary">{nameHint}</span>}
      </h3>
      <div className={chatsClass(current)}>{children}</div>
    </section>
  );
}

/**
 * One environment in the rail: a heading with its coloured tile and its name, and under
 * it, while it is open, its folders (when it has more than one) and its chats, hung
 * from the tile on a line. A click opens
 * or closes it; the plus starts a chat there, and the menu holds the rest. Closing
 * the environment this window is in keeps the open chat's row, so the chat on screen
 * always has its place in the list.
 */
export function RailEnvironment({
  environment, current, expanded, activity, tabStop, onFocusRow, onToggle, onNewChat, onRename, menuItems, children, pinned, nameHint,
}: Props) {
  const { t } = useTranslation('shell');
  // With the button that opened it. A menu asked for on the row itself gives the focus back to where it was.
  const [menu, setMenu] = useState<{ x: number; y: number; trigger?: RefObject<HTMLElement> } | null>(null);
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
    if (menu) {
      setMenu(null);
      return;
    }
    const box = moreRef.current?.getBoundingClientRect();
    setMenu({ x: box?.left ?? 0, y: box?.bottom ?? 0, trigger: moreRef });
  };

  const folders = [environment.mainProject, ...environment.linkedProjects];
  const several = folders.length > 1;
  const newChatLabel = t('rail.newChatIn', { name: environment.name });
  const actionClass = 'rail-touch-action grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[6px] text-text-secondary hover:bg-surface-pressed hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
  const activityLabel = activity ? t(activity === 'waiting' ? 'rail.waiting' : 'rail.running') : '';

  return (
    <section aria-label={environment.name} data-rail-environment-key={environment.key} className="mt-1.5">
      <div className="group/env relative flex h-[34px] items-center rounded-[8px] hover:bg-surface-hover" onContextMenu={handleContextMenu}>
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
            className="mx-2.5 min-w-0 flex-1 border-b border-border-strong bg-transparent text-title font-medium text-text-primary outline-none"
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
            className={`flex h-full min-w-0 flex-1 items-center gap-1.5 rounded-[8px] ps-2.5 text-start text-title font-semibold focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus pe-[64px] ${current ? 'text-text-primary' : 'text-text-secondary hover:text-text-primary'}`}
          >
            <EnvironmentTile environment={environment} several={several} />
            <span className="truncate">{environment.name}</span>
            {nameHint && <span data-rail-environment-hint className="max-w-[45%] shrink-0 truncate text-label font-normal text-text-tertiary">{nameHint}</span>}
            <ChevronRightIcon width={12} height={12} strokeWidth={2.2} aria-hidden="true" className={`shrink-0 text-text-tertiary transition-transform rtl:-scale-x-100 ${expanded ? 'rotate-90' : ''}`} />
            <span className="min-w-0 flex-1" />
            {activity && (expanded
              ? <RailStatusMark status={activity} label={activityLabel} className="me-1 group-hover/env:hidden group-focus-within/env:hidden" />
              : (
                // Closed, it says in words what its chats are doing: the word is drawn by CSS so
                // the heading's text stays its name, and the mark carries it for a screen reader.
                <span
                  role="img"
                  aria-label={activityLabel}
                  data-label={activityLabel}
                  data-rail-environment-activity={activity}
                  className={`flex h-[20px] shrink-0 items-center gap-1 rounded-full px-1.5 text-caption font-medium after:content-[attr(data-label)] group-hover/env:hidden group-focus-within/env:hidden ${activity === 'waiting' ? 'bg-state-warning-fg/15 text-state-warning-fg' : 'bg-accent-primary/15 text-accent-primary'}`}
                >
                  <RailStatusMark status={activity} />
                </span>
              ))}
          </button>
        )}
        {!isEditing && (
          <div className="rail-env-actions absolute inset-y-0 end-1 flex items-center gap-0.5">
            <button type="button" onClick={onNewChat} tabIndex={tabStop ? 0 : -1} aria-label={newChatLabel} title={newChatLabel} className={actionClass}>
              <ChatBubbleLeftEllipsisIcon width={16} height={16} aria-hidden="true" />
            </button>
            <button ref={moreRef} type="button" onClick={openMenuFromButton} aria-haspopup="menu" aria-expanded={menu !== null} tabIndex={tabStop ? 0 : -1} aria-label={t('rail.moreActions', { title: environment.name })} className={actionClass}>
              <EllipsisHorizontalIcon width={16} height={16} aria-hidden="true" />
            </button>
          </div>
        )}
      </div>
      {expanded && (
        <div className={chatsClass(current)}>
          {several && (
            <p className="truncate px-2.5 pb-1 text-label text-text-tertiary" title={folders.join('\n')}>
              {folders.map(workingDirName).join(' · ')}
            </p>
          )}
          {children}
        </div>
      )}
      {!expanded && pinned && (
        <div className={chatsClass(current)}>{pinned}</div>
      )}
      {menu && (
        <RailMenu
          x={menu.x}
          y={menu.y}
          label={environment.name}
          items={menuItems(startRename)}
          trigger={menu.trigger}
          onClose={() => setMenu(null)}
        />
      )}
    </section>
  );
}
