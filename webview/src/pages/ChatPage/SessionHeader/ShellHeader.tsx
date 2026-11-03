import { useMemo } from 'react';
import { Dock } from './dock/Dock';
import { OverflowMenu } from './dock/OverflowMenu';
import { ConversationToolsButton } from '@/components/ConversationTools/ConversationToolsButton';
import { ExportChatButton } from './ExportChatButton';
import { RailToggleButton } from '@/components/AppShell/RailToggleButton';
import { useAppShell } from '@/components/AppShell/AppShellContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { WorkspaceGlyph } from '@/components/Workspaces/WorkspaceGlyph';
import { displayNameOf } from '@/hooks/useProjectsList';
import { isSameWorkingDir, workingDirName } from '@/shared';
import { WindowControls } from '@/components/AppShell/WindowControls';
import { useTranslation } from '@/i18n';
import { useSessionParent } from '@/hooks/useSessionParent';
import { useReviewSheetRequest } from '@/components/ReviewSheet/reviewSheetStore';

/**
 * The top of the conversation column inside the app shell (board 2A's title
 * row, minus the window buttons the operating system draws): the session's
 * title, a quiet chip naming the project, and the controls that were already in
 * the top bar (conversation tools, dock, the more menu). The model is a chip in
 * the composer's bottom row now, where board 2A puts it.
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
  const { railVisible, narrow, projects: { projects, projectMeta } } = useAppShell();

  const workingDirectory = workingDir?.workingDirectory ?? null;
  // No list holds a child chat, so its title comes from the task it runs.
  const childChat = useSessionParent(currentSessionId, workingDirectory);
  const title = currentSession?.title || childChat?.title || t('header.newChat');
  // An open review sits at the window's edge beside this row, so the window's buttons are on it.
  const reviewOpen = useReviewSheetRequest() !== null;
  const projectName = useMemo(() => {
    if (!workingDirectory) return null;
    const known = projects.find((p) => isSameWorkingDir(p.path, workingDirectory));
    return known ? displayNameOf(known, projectMeta) : workingDirName(workingDirectory);
  }, [projects, projectMeta, workingDirectory]);

  return (
    <div data-window-drag className="workbench-session-header flex h-full items-center gap-2 bg-surface-sunken ps-2 pe-0">
      <div className="flex shrink-0 items-center empty:hidden">
        {(!railVisible || narrow) && <RailToggleButton />}
      </div>
      <div className="flex min-w-0 flex-1 items-center justify-center gap-2.5">
        <h1 className="m-0 min-w-0 truncate text-[1rem] font-semibold leading-tight" title={title}>{title}</h1>
        {listedWorkspace && (
          <span
            data-workspace-chip
            data-no-window-drag
            className="inline-flex max-w-[40%] shrink-0 items-center gap-1.5 rounded-full border border-border-default bg-surface-raised px-2 py-px text-[0.923rem] text-text-secondary max-[900px]:hidden"
            title={listedWorkspace.projects.map((project) => project.name).join(', ')}
          >
            <WorkspaceGlyph size={14} projectCount={listedWorkspace.projects.length} outline="rgb(var(--surface-raised-rgb))" />
            <span className="sr-only">{tw('header.workspace')}: </span>
            <span className="truncate">{listedWorkspace.workspace.name}</span>
          </span>
        )}
        {projectName && !listedWorkspace && (
          <span
            data-no-window-drag
            className="max-w-[40%] shrink-0 truncate rounded-full border border-border-default bg-surface-raised px-2 py-px text-[0.923rem] text-text-secondary max-[900px]:hidden"
            title={workingDirectory ?? undefined}
          >
            <span className="sr-only">{t('header.project')}: </span>
            {projectName}
          </span>
        )}
      </div>
      <div className="flex shrink-0 items-center justify-end gap-1">
        <ExportChatButton />
        <ConversationToolsButton />
        <Dock />
        <OverflowMenu />
      </div>
      {!reviewOpen && <WindowControls />}
    </div>
  );
}
