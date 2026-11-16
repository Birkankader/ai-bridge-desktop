import { createContext, useContext, type ReactNode } from 'react';
import { ArrowsPointingInIcon, ArrowsPointingOutIcon, ChevronLeftIcon, ChevronRightIcon, XMarkIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { projectOfFile } from '@/workspaces/groupByProject';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import type { GitState, WorkspaceProject } from '@/workspaces/types';
import { directoryHint } from '@/pages/ChatPage/message-renderers/stepSummary';
import { reviewShortcutLabel } from './reviewShortcuts';
import { ReviewFilePicker } from './ReviewFilePicker';

/**
 * What the frame gives the panes it holds: the id that names the dialog, a place
 * to say "Escape is mine right now" (a note being written, the explanation box),
 * and the way to close.
 */
export interface SheetContextValue {
  titleId: string;
  /** Register a handler for Escape; it returns true when it used the key. Returns the unregister function. */
  registerEscape(handler: () => boolean): () => void;
  close(): void;
  /** The sheet fills the window rather than the 88% default. */
  expanded: boolean;
  /** Fill the window, or go back. In the side dock: open the larger review on [filePath]. */
  toggleExpanded(filePath?: string): void;
  /**
   * Drawn in the chat's side dock rather than the review sheet: the dock has its own close, and the
   * review keys (which belong to the sheet) are left to it.
   */
  docked?: boolean;
}

export const SheetContext = createContext<SheetContextValue | null>(null);

export function useSheet(): SheetContextValue {
  const value = useContext(SheetContext);
  if (!value) throw new Error('useSheet must be used within the review sheet');
  return value;
}

/** One file (or proposal) of the review, as the file bar and the stepper list it. */
export interface SheetPill {
  key: string;
  /** The file name. */
  label: string;
  /** The full path, for the tooltip. */
  title: string;
  added: number;
  removed: number;
  /** A word after the counts, such as "next" or "waiting". */
  tag?: string;
}

/**
 * A run of consecutive pills that belong to one project (board 2E), with what
 * the project's header says about it. Present only when the files of the review
 * span several projects.
 */
export interface SheetPillGroup {
  key: string;
  /** The project, or null for files that lie in none of the workspace's projects. */
  project: WorkspaceProject | null;
  /** Position of the group's first pill in {@link SheetNav.pills}. */
  from: number;
  count: number;
  /** The project's branch and uncommitted changes, when the backend could say. */
  git?: GitState;
}

/** The files of the review and which one is on screen. */
export interface SheetNav {
  pills: readonly SheetPill[];
  index: number;
  onSelect(index: number): void;
  /** The pills grouped by project. Absent when the review sits in one project. */
  groups?: readonly SheetPillGroup[];
}

/** The group the file at [index] belongs to, if the review is grouped. */
export function groupOfIndex(nav: SheetNav | undefined, index: number): SheetPillGroup | undefined {
  return nav?.groups?.find((group) => index >= group.from && index < group.from + group.count);
}

/**
 * A path split for the title: the file name, and a hint for the folder it is in.
 * The hint is the one the permission card gives (directoryHint): the folder
 * relative to the project when the file is inside it, so the card and the sheet
 * name a file's place in the same words.
 */
export function splitPath(filePath: string, workingDirectory?: string | null): { name: string; dir: string } {
  const normal = filePath.replace(/\\/g, '/');
  const name = normal.slice(normal.lastIndexOf('/') + 1);
  return { name, dir: directoryHint(filePath, workingDirectory) };
}

interface HeaderProps {
  kicker: string;
  filePath: string;
  added: number;
  removed: number;
  nav?: SheetNav;
  /** False for a pane that is mounted but hidden: only the one on screen names the dialog. */
  titled?: boolean;
  /** In the side dock: the pane's own controls, drawn in this row instead of a row of their own. */
  actions?: ReactNode;
}

/** The sheet's top row: close, which file and whose change, how big, and the file stepper. */
export function SheetHeader(props: HeaderProps) {
  const { docked } = useSheet();
  return docked ? <DockedHeader {...props} /> : <FullHeader {...props} />;
}

const DOCK_ICON = 'grid h-[26px] w-[26px] shrink-0 place-items-center rounded-[6px] text-text-tertiary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

/**
 * One row in the side dock, where the file list above already says which file and where it is
 * among the others: the name and its folder, how big, the pane's controls and the larger review.
 */
function DockedHeader({ filePath, added, removed, nav, titled = true, actions }: HeaderProps) {
  const { t } = useTranslation('review');
  const { titleId, toggleExpanded } = useSheet();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const { name, dir } = splitPath(filePath, workingDirectory);
  return (
    <>
    {titled && nav && nav.pills.length > 1 && <DockFileList nav={nav} />}
    <header className="flex h-[36px] shrink-0 items-center gap-[8px] border-b border-border-subtle ps-[12px] pe-[6px]">
      <h2 id={titled ? titleId : undefined} dir="ltr" className="m-0 flex min-w-0 items-baseline gap-[6px] whitespace-nowrap" title={filePath}>
        <span className="truncate font-mono text-body-sm font-semibold text-text-primary">{name}</span>
        {dir && <span className="truncate text-label font-normal text-text-tertiary">{dir}</span>}
      </h2>
      <span dir="ltr" className="inline-flex shrink-0 gap-[6px] font-mono text-label" aria-label={t('stat.label', { added, removed })}>
        <span style={{ color: 'var(--diff-add-text)' }}>+{added}</span>
        <span style={{ color: 'var(--diff-delete-text)' }}>−{removed}</span>
      </span>
      <span className="flex-1" />
      {actions}
      <button type="button" onClick={() => toggleExpanded(filePath)} aria-label={t('sheet.openLarger')} title={t('sheet.openLarger')} className={DOCK_ICON}>
        <ArrowsPointingOutIcon className="h-[15px] w-[15px]" aria-hidden />
      </button>
    </header>
    </>
  );
}

/**
 * The dock's file list: one row a file, as narrow as the dock, in place of the sheet's pills and
 * stepper. It scrolls by itself past a few rows so the diff keeps the room.
 */
function DockFileList({ nav }: { nav: SheetNav }) {
  const { t } = useTranslation('review');
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  return (
    <ul aria-label={t('files.label')} data-testid="review-dock-files" className="m-0 max-h-[30%] shrink-0 list-none overflow-y-auto border-b border-border-subtle p-[4px]">
      {nav.pills.map((pill, position) => {
        const current = position === nav.index;
        const { dir } = splitPath(pill.title, workingDirectory);
        return (
          <li key={pill.key}>
            <button
              type="button"
              aria-current={current ? 'true' : undefined}
              title={pill.title}
              onClick={() => nav.onSelect(position)}
              className={`flex h-[26px] w-full items-center gap-[8px] rounded-[6px] px-[8px] text-start text-body-sm hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${current ? 'bg-surface-pressed text-text-primary' : 'text-text-secondary'}`}
            >
              <span dir="ltr" className="flex min-w-0 flex-1 items-baseline gap-[6px] whitespace-nowrap">
                <span className="truncate font-mono">{pill.label}</span>
                {dir && <span className="truncate text-label text-text-tertiary">{dir}</span>}
              </span>
              {pill.tag && <span className="shrink-0 text-label text-accent-primary">{pill.tag}</span>}
              <span dir="ltr" className="inline-flex shrink-0 gap-[6px] font-mono text-label">
                <span style={{ color: 'var(--diff-add-text)' }}>+{pill.added}</span>
                <span style={{ color: 'var(--diff-delete-text)' }}>−{pill.removed}</span>
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** A small icon button for a pane's control in the docked header. */
export function DockIconButton({ label, pressed, onClick, children }: { label: string; pressed?: boolean; onClick(): void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      className={`${DOCK_ICON} ${pressed ? 'bg-surface-pressed text-text-primary' : ''}`}
    >
      {children}
    </button>
  );
}

function FullHeader({ kicker, filePath, added, removed, nav, titled = true }: HeaderProps) {
  const { t } = useTranslation('review');
  const { titleId, close, expanded, toggleExpanded } = useSheet();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const group = groupOfIndex(nav, nav?.index ?? 0);
  // In a workspace the file's project is named whichever way the sheet was opened: the
  // grouped session review knows it already, a pending edit is looked up from its path.
  const chatWorkspace = useChatWorkspace();
  const project = group
    ? group.project
    : chatWorkspace && chatWorkspace.projects.length > 1 ? projectOfFile(filePath, chatWorkspace.projects) : null;
  const { name, dir } = splitPath(filePath, project?.path ?? workingDirectory);
  const count = nav?.pills.length ?? 0;

  return (
    <header className="flex items-center gap-[12px] border-b border-border-default py-[12px] ps-[12px] pe-[20px]">
      <button
        type="button"
        onClick={close}
        aria-label={t('sheet.close')}
        title={t('sheet.close')}
        className="grid h-[32px] w-[32px] shrink-0 place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary"
      >
        <XMarkIcon className="h-[16px] w-[16px]" aria-hidden />
      </button>

      <div className="flex min-w-0 flex-col gap-px">
        <span className="text-label text-text-secondary">{kicker}</span>
        <h2
          id={titled ? titleId : undefined}
          dir="ltr"
          className="m-0 flex items-baseline gap-[8px] whitespace-nowrap font-mono text-display font-medium text-text-primary"
        >
          {project && (
            <span className="self-center">
              <ProjectTag name={project.name} colorIndex={project.colorIndex} title={project.path} />
            </span>
          )}
          <span className="truncate">{name}</span>
          {dir && (
            <span className="truncate text-body-sm font-normal text-text-secondary" title={filePath}>
              {dir}
            </span>
          )}
        </h2>
      </div>

      <span className="flex-1" />

      <button
        type="button"
        onClick={() => toggleExpanded()}
        aria-pressed={expanded}
        aria-label={expanded ? t('sheet.restore') : t('sheet.expand')}
        title={expanded ? t('sheet.restore') : t('sheet.expand')}
        className="grid h-[32px] w-[32px] shrink-0 place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary"
      >
        {expanded
          ? <ArrowsPointingInIcon className="h-[16px] w-[16px]" aria-hidden />
          : <ArrowsPointingOutIcon className="h-[16px] w-[16px]" aria-hidden />}
      </button>

      <span
        dir="ltr"
        className="inline-flex shrink-0 gap-[6px] font-mono text-body-sm"
        aria-label={t('stat.label', { added, removed })}
      >
        <span style={{ color: 'var(--diff-add-text)' }}>+{added}</span>
        <span style={{ color: 'var(--diff-delete-text)' }}>−{removed}</span>
      </span>

      {nav && <FileStepper index={nav.index} count={count} onSelect={nav.onSelect} />}
    </header>
  );
}

export function FileStepper({ index, count, onSelect }: { index: number; count: number; onSelect(index: number): void }) {
  const { t } = useTranslation('review');
  if (count < 2) return null;
  return (
    <div className="inline-flex shrink-0 items-center gap-[2px] text-body tabular-nums" role="group" aria-label={t('stepper.label')}>
      <button
        type="button"
        disabled={index <= 0}
        onClick={() => onSelect(index - 1)}
        aria-label={t('stepper.previous')}
        title={`${t('stepper.previous')} (${reviewShortcutLabel('previous-file')})`}
        className="grid h-[32px] w-[32px] place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:text-text-disabled disabled:hover:bg-transparent"
      >
        <ChevronLeftIcon className="h-[16px] w-[16px] rtl:-scale-x-100" aria-hidden />
      </button>
      <span className="px-[4px]" dir="ltr" aria-live="polite">
        {t('stepper.position', { current: index + 1, total: count })}
      </span>
      <button
        type="button"
        disabled={index >= count - 1}
        onClick={() => onSelect(index + 1)}
        aria-label={t('stepper.next')}
        title={`${t('stepper.next')} (${reviewShortcutLabel('next-file')})`}
        className="grid h-[32px] w-[32px] place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary disabled:text-text-disabled disabled:hover:bg-transparent"
      >
        <ChevronRightIcon className="h-[16px] w-[16px] rtl:-scale-x-100" aria-hidden />
      </button>
    </div>
  );
}

/**
 * The row under the header: the files of the review as pills, and on the far
 * side [aside] (how far the reviewer has got). Absent when there is nothing to
 * put in either end.
 */
export function SheetSubBar({ nav, aside, searchable = false }: { nav?: SheetNav; aside?: ReactNode; searchable?: boolean }) {
  const sheet = useContext(SheetContext);
  const { t } = useTranslation('review');
  const { t: tw } = useTranslation('workspaces');
  // In the side dock the file list above the pane is the way between files.
  const docked = sheet?.docked ?? false;
  const many = !docked && nav !== undefined && nav.pills.length > 1;
  if (!many && !aside) return null;
  if (docked) {
    return (
      <div className="flex shrink-0 flex-wrap items-center justify-end gap-[8px] border-b border-border-subtle px-[12px] py-[4px] text-body-sm">
        {aside}
      </div>
    );
  }

  const grouped = many && nav.groups !== undefined && nav.groups.length > 1;

  const pillButton = (pill: SheetPill, position: number) => (
    <button
      key={pill.key}
      type="button"
      title={pill.title}
      aria-current={position === nav?.index ? 'true' : undefined}
      onClick={() => nav?.onSelect(position)}
      className={`inline-flex h-[28px] items-center gap-[8px] rounded-[7px] border px-[10px] font-mono text-body-sm ${
        position === nav?.index
          ? 'border-accent-primary bg-accent-primary-subtle text-text-primary'
          : 'border-border-default text-text-secondary hover:bg-surface-hover'
      }`}
    >
      <span dir="ltr">{pill.label}</span>
      <span className="inline-flex gap-[4px]" dir="ltr" aria-hidden>
        <span style={{ color: 'var(--diff-add-text)' }}>+{pill.added}</span>
        <span style={{ color: 'var(--diff-delete-text)' }}>−{pill.removed}</span>
      </span>
      {pill.tag && <span className="font-sans text-label">{pill.tag}</span>}
    </button>
  );

  return (
    <div className="relative flex flex-wrap items-center gap-[8px] border-b border-border-subtle px-[20px] py-[8px] text-body">
      {grouped && (
        <nav className="flex min-w-0 flex-1 flex-col gap-[8px]" aria-label={t('files.label')}>
          {nav.groups?.map((group) => (
            <section
              key={group.key}
              aria-label={group.project ? tw('review.group', { project: group.project.name }) : tw('review.groupOutside')}
              data-testid="review-project-group"
              className="flex min-w-0 flex-wrap items-center gap-[8px]"
            >
              <ProjectGroupHeader group={group} />
              {nav.pills.slice(group.from, group.from + group.count).map((pill, offset) => pillButton(pill, group.from + offset))}
            </section>
          ))}
        </nav>
      )}
      {many && searchable && !grouped && <ReviewFilePicker
        registerEscape={sheet?.registerEscape}
        files={nav.pills.map(pill => ({ path: pill.title, detail: `+${pill.added} −${pill.removed}` }))}
        selected={nav.pills[nav.index].title} onSelect={path => nav.onSelect(nav.pills.findIndex(pill => pill.title === path))}
      />}
      {many && !searchable && !grouped && (
        <nav className="flex min-w-0 flex-wrap items-center gap-[8px]" aria-label={t('files.label')}>
          {nav.pills.map((pill, position) => pillButton(pill, position))}
        </nav>
      )}
      <span className="flex-1" />
      {aside}
    </div>
  );
}

/** A project header in the grouped file bar: its tag, its branch and how many changes are not committed. */
function ProjectGroupHeader({ group }: { group: SheetPillGroup }) {
  const { t: tw } = useTranslation('workspaces');
  const { project, git } = group;
  return (
    <span className="inline-flex items-center gap-[8px]">
      {project ? (
        <ProjectTag name={project.name} colorIndex={project.colorIndex} title={project.path} />
      ) : (
        <span className="text-label font-semibold text-text-secondary">{tw('review.groupOutside')}</span>
      )}
      {git?.branch && (
        <span className="inline-flex items-center gap-[4px] text-label text-text-secondary">
          <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
            <circle cx="5" cy="4" r="1.6" /><circle cx="5" cy="12" r="1.6" /><circle cx="11" cy="6" r="1.6" />
            <path d="M5 5.6v4.8M11 7.6c0 2-2 2.4-6 3" />
          </svg>
          {git.branch}
        </span>
      )}
      {git && (
        <span className="text-label text-text-secondary">
          {git.changedFiles > 0 ? tw('review.git', { count: git.changedFiles }) : tw('review.gitClean')}
        </span>
      )}
    </span>
  );
}
