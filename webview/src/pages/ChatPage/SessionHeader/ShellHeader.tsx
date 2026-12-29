import { useMemo, useRef } from 'react';
import { ChatTabs } from './ChatTabs';
import { CommandsButton } from './CommandsButton';
import { MoreMenu } from './MoreMenu';
import { PanelsButton } from './PanelsButton';
import { SummaryButton } from '../summary/SummaryButton';
import { TaskBoardButton } from './TaskBoardButton';
import { YourTurnButton } from './YourTurnButton';
import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { useAppShell } from '@/components/AppShell/AppShellContext';
import { useRunningSessions } from '@/components/AppShell/useRunningSessions';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { WorkspaceGlyph } from '@/components/Workspaces/WorkspaceGlyph';
import { displayNameOf } from '@/hooks/useProjectsList';
import { isSameWorkingDir, workingDirName } from '@/shared';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useTranslation } from '@/i18n';
import { useElementWidth } from '@/hooks/useElementWidth';
import { useSessionParent } from '@/hooks/useSessionParent';
import { useReviewSheetRequest } from '@/components/ReviewSheet/reviewSheetStore';

/** Below this width the buttons with words keep their icons only. */
const COMPACT_PX = 900;
/** Below this one (a phone) the project's commands are left out: the title needs the room. */
const NARROW_PX = 480;

/**
 * The top of the conversation column inside the app shell (board 2A's title
 * row, minus the window buttons the operating system draws): the open chats as a
 * browser's tabs (where they have no room, the session's title and a quiet chip naming the
 * project), and at the end the way to a chat that waits for the user, the project's
 * commands, the buttons of the summary and of the panels, the subtasks of a built-in chat once it has any, and the ⋮ menu with the
 * chat's tools. The model is a chip in the composer's bottom row now, where
 * board 2A puts it.
 *
 * What the rail now owns is not drawn here: the session dropdown, the project
 * switcher, the new-chat button and the brand. The toggle shows up at the start
 * while the rail is away, and stays while the narrow window's drawer is open
 * (inert beneath it): it is what opened the drawer, and the drawer hands focus
 * back to its opener on close, so the opener has to still be there to take it.
 */
export function ShellHeader() {
  const { t } = useTranslation('shell');
  const { t: tw } = useTranslation('workspaces');
  const { currentSession, currentSessionId } = useSessionContext();
  // A hidden workspace only keeps a chat's link; it is not a place the user named, so no chip.
  const chatWorkspace = useChatWorkspace();
  const listedWorkspace = chatWorkspace && !chatWorkspace.workspace.hidden ? chatWorkspace : null;
  const workingDir = useWorkingDirOrNull();
  const { railVisible, narrow, showRail, projects: { projects, projectMeta } } = useAppShell();

  const showEnvironment = () => {
    showRail();
    requestAnimationFrame(() => {
      const current = document.querySelector<HTMLElement>('[data-rail-environment][aria-current="true"]');
      current?.scrollIntoView?.({ block: 'nearest' });
      current?.focus({ preventScroll: true });
    });
  };
  const workingDirectory = workingDir?.workingDirectory ?? null;
  const folderless = useSettingsOrNull()?.chatWithoutFolder;
  // No list holds a child chat, so its title comes from the task it runs.
  const childChat = useSessionParent(currentSessionId, workingDirectory);
  const knownTitle = currentSession?.title || childChat?.title || '';
  const title = knownTitle || t('header.newChat');
  const running = useRunningSessions();
  const header = useRef<HTMLDivElement>(null);
  const width = useElementWidth(header);
  const compact = width > 0 && width < COMPACT_PX;
  // An open review sits at the window's edge beside this row, so the window's buttons are on it.
  const reviewOpen = useReviewSheetRequest() !== null;
  const projectName = useMemo(() => {
    if (!workingDirectory) return null;
    const known = projects.find((p) => isSameWorkingDir(p.path, workingDirectory));
    return known ? displayNameOf(known, projectMeta) : workingDirName(workingDirectory);
  }, [projects, projectMeta, workingDirectory]);

  return (
    <div ref={header} data-window-drag className="workbench-shell-header flex h-full items-center gap-2 bg-surface-base ps-3 pe-0">
      <div className="flex shrink-0 items-center empty:hidden">
        {(!railVisible || narrow) && <RailToggleButton />}
      </div>
      <ChatTabs title={knownTitle} running={running}>
        <h1 className="m-0 min-w-0 truncate text-title font-medium leading-tight" title={title}>{title}</h1>
        {listedWorkspace && (
          <button type="button" onClick={showEnvironment}
            data-workspace-chip
            data-no-window-drag
            className="inline-flex max-w-[40%] shrink-0 items-center gap-1.5 rounded-full border border-border-default bg-surface-raised px-2 py-px text-label text-text-secondary"
            title={listedWorkspace.projects.map((project) => project.name).join(', ')}
          >
            <WorkspaceGlyph size={14} projectCount={listedWorkspace.projects.length} outline="rgb(var(--surface-raised-rgb))" />
            <span className="sr-only">{tw('header.workspace')}: </span>
            <span className="truncate">{listedWorkspace.workspace.name}</span>
          </button>
        )}
        {projectName && !listedWorkspace && !folderless && (
          <button type="button" onClick={showEnvironment}
            data-no-window-drag
            className="max-w-[40%] shrink-0 truncate rounded-full border border-border-default bg-surface-raised px-2 py-px text-label text-text-secondary"
            title={workingDirectory ?? undefined}
          >
            <span className="sr-only">{t('header.project')}: </span>
            {projectName}
          </button>
        )}
      </ChatTabs>
      <div className="flex shrink-0 items-center justify-end gap-1">
        <YourTurnButton running={running} onScreen={currentSessionId} compact={compact} />
        {workingDirectory && !folderless && !(width > 0 && width < NARROW_PX) && (
          <CommandsButton key={workingDirectory} workingDir={workingDirectory} compact={compact} />
        )}
        <SummaryButton />
        <PanelsButton />
        <TaskBoardButton />
        <MoreMenu />
      </div>
      {!reviewOpen && <WindowControls />}
    </div>
  );
}
