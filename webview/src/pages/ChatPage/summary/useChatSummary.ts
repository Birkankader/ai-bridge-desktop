import { useEffect, useMemo, type RefObject } from 'react';
import { useAppShell } from '@/components/AppShell/AppShellContext';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { useElementWidth } from '@/hooks/useElementWidth';
import { displayNameOf } from '@/hooks/useProjectsList';
import { isSameWorkingDir, workingDirName } from '@/shared';
import type { SessionFileChange } from '../changes/sessionChanges';
import { isRepository, useGitSummary, useKeepGitSummaries } from './gitSummary';
import type { SummaryFolder } from './SummaryColumn';
import { setSummaryRoom, SUMMARY_ROOM_PX, useSummaryPlace, type SummaryPlace } from './summaryState';

/**
 * What the chat page needs of the summary: the folders of the chat (its project first, then the
 * others of its environment; none in a chat without a project), the name of the environment, and
 * where the summary stands. It keeps the Git answers of those folders current.
 */
export function useChatSummary({ page, working, changes, covered }: {
  page: RefObject<HTMLElement>;
  working: boolean;
  changes: readonly SessionFileChange[];
  /** Something else stands where the summary would (the task board). */
  covered: boolean;
}): { folders: readonly SummaryFolder[]; environment: string | undefined; place: SummaryPlace } {
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const folderless = useSettingsOrNull()?.chatWithoutFolder ?? false;
  const { projects: { projects, projectMeta } } = useAppShell();
  const workspace = useChatWorkspace();

  const folders = useMemo<readonly SummaryFolder[]>(() => {
    if (!workingDirectory || folderless) return [];
    const known = projects.find((project) => isSameWorkingDir(project.path, workingDirectory));
    const main = { name: known ? displayNameOf(known, projectMeta) : workingDirName(workingDirectory), path: workingDirectory };
    const others = (workspace?.projects ?? [])
      .filter((project) => !isSameWorkingDir(project.path, workingDirectory))
      .map((project) => ({ name: project.name, path: project.path }));
    return [main, ...others];
  }, [folderless, projectMeta, projects, workingDirectory, workspace]);

  const paths = useMemo(() => folders.map((folder) => folder.path), [folders]);
  const edits = useMemo(() => changes.map((file) => `${file.path}:${file.added}:${file.removed}`).join('\n'), [changes]);
  useKeepGitSummaries(paths, working, edits);

  const offered = isRepository(useGitSummary(folders[0]?.path ?? null));
  const width = useElementWidth(page);
  const room = width >= SUMMARY_ROOM_PX;
  useEffect(() => { setSummaryRoom({ offered, room, covered }); }, [offered, room, covered]);
  // Leaving the chat for another page takes the button's reason with it.
  useEffect(() => () => setSummaryRoom({ offered: false, room: false, covered: false }), []);

  const place = useSummaryPlace();
  const named = workspace && !workspace.workspace.hidden && folders.length > 1 ? workspace.workspace.name : undefined;
  return { folders, environment: named, place };
}
