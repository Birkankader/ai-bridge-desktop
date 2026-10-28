import { Link } from 'react-router-dom';
import { CheckIcon, PencilSquareIcon, PlusIcon } from '@heroicons/react/24/outline';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { useTranslation } from '@/i18n';
import { workspaceHref } from '@/workspaces/links';
import { filterWorkspaces } from '@/workspaces/pickerFilter';
import { projectsOfWorkspace } from '@/workspaces/projectTags';
import { ProjectTag } from './ProjectTag';
import { WorkspaceGlyph } from './WorkspaceGlyph';

interface Props {
  /** Called when a row is followed, so the menu around the section can close. */
  onNavigate: () => void;
  /** What the menu's search field holds: only the workspaces it matches are listed. */
  query?: string;
}

/**
 * The workspaces at the top of the project picker (board 2G): each with its glyph,
 * its name and its projects as tags, above the projects. Followed, a row makes
 * the window's context that workspace. The workspace this window is in carries a
 * check. Hidden workspaces are never listed. "New workspace" opens the dialog on
 * the window's project as the main project (in a workspace window, that
 * workspace's own main project), since that is the project the user is in.
 *
 * Draws nothing until the backend has answered with workspaces it knows.
 */
export function WorkspacePickerSection({ onNavigate, query = '' }: Props) {
  const { t } = useTranslation('workspaces');
  const workspaces = useWorkspacesOrNull();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  if (!workspaces || workspaces.status !== 'ready') return null;

  const currentId = workspaces.windowWorkspace?.workspace.id ?? null;
  const listed = filterWorkspaces(workspaces.visible, query);

  return (
    <section aria-label={t('picker.heading')} className="border-b border-border-default pb-1">
      <h3 className="m-0 px-2.5 pb-1 pt-2 text-[0.9615rem] font-semibold text-text-secondary">{t('picker.heading')}</h3>
      <ul className="m-0 list-none p-0">
        {listed.map((workspace) => {
          const current = workspace.id === currentId;
          return (
            <li key={workspace.id} className="flex items-center">
              <Link
                to={workspaceHref(workspace)}
                aria-current={current ? 'true' : undefined}
                onClick={(event) => {
                  // Modifier-key clicks fall through to the host, as the project rows do.
                  if (event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return;
                  onNavigate();
                }}
                className={`flex min-w-0 flex-1 items-center gap-2.5 px-2.5 py-1.5 hover:bg-[var(--surface-hover)] ${current ? 'bg-[var(--surface-selected)]' : ''}`}
              >
                <WorkspaceGlyph size={18} projectCount={1 + workspace.linkedProjects.length} outline="rgb(var(--surface-raised-rgb))" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-xs font-semibold text-text-primary">{workspace.name}</span>
                  <span className="mt-0.5 flex flex-wrap gap-1">
                    {projectsOfWorkspace(workspace).map((project) => (
                      <ProjectTag key={project.path} name={project.name} colorIndex={project.colorIndex} title={project.path} />
                    ))}
                  </span>
                </span>
                {current && <CheckIcon width={16} height={16} aria-hidden="true" className="shrink-0 text-accent-primary-hover" />}
              </Link>
              <button
                type="button"
                onClick={() => {
                  onNavigate();
                  workspaces.openEditDialog(workspace.id);
                }}
                aria-label={t('list.editLabel', { name: workspace.name })}
                title={t('list.edit')}
                className="me-1 grid h-7 w-7 shrink-0 place-items-center rounded text-text-tertiary hover:bg-[var(--surface-hover)] hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                <PencilSquareIcon width={14} height={14} aria-hidden="true" />
              </button>
            </li>
          );
        })}
      </ul>
      <button
        type="button"
        onClick={() => {
          onNavigate();
          workspaces.openCreateDialog(workingDirectory);
        }}
        className="flex w-full items-center gap-2.5 px-2.5 py-1.5 text-start text-xs font-semibold text-accent-primary-hover hover:bg-[var(--surface-hover)] focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
      >
        <PlusIcon width={16} height={16} aria-hidden="true" />
        {t('newWorkspace')}
      </button>
      <h3 className="m-0 px-2.5 pb-0.5 pt-2 text-[0.9615rem] font-semibold text-text-secondary">{t('picker.projects')}</h3>
    </section>
  );
}
