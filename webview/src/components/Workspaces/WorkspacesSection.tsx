import { Link } from 'react-router-dom';
import { PencilSquareIcon, PlusIcon, TrashIcon } from '@heroicons/react/24/outline';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { useTranslation } from '@/i18n';
import { workspaceHref } from '@/workspaces/links';
import { filterWorkspaces } from '@/workspaces/workspaceModel';
import { projectsOfWorkspace } from '@/workspaces/projectTags';
import { workingDirName } from '@/shared';
import { ProjectTag } from './ProjectTag';
import { WorkspaceGlyph } from './WorkspaceGlyph';

interface Props {
  /** The Projects page's search text; the workspaces narrow with the projects. */
  query: string;
}

/**
 * The environments of several folders on the Projects page (board 2C): a row for
 * each listed workspace, above the projects. Hidden workspaces are not listed.
 * Each row opens the workspace and carries the edit and delete actions; delete
 * asks first, in the page (the host's `confirm()` is not available).
 *
 * Draws nothing until the backend has answered with workspaces it knows, so a
 * build without them shows the Projects page exactly as before.
 */
export function WorkspacesSection({ query }: Props) {
  const { t } = useTranslation('workspaces');
  const workspaces = useWorkspacesOrNull();
  const { confirm, confirmDialog } = useConfirmDialog();

  if (!workspaces || workspaces.status !== 'ready') return null;
  const listed = filterWorkspaces(workspaces.visible, query);
  // While searching, an empty result is the project list's to report.
  if (query.trim() && listed.length === 0) return null;

  const remove = async (id: string, name: string, main: string) => {
    const sure = await confirm({
      title: t('dialog.deleteConfirmTitle', { name }),
      message: t('dialog.deleteConfirmBody', { project: workingDirName(main) }),
      confirmLabel: t('dialog.deleteConfirm'),
      cancelLabel: t('dialog.deleteCancel'),
      variant: 'danger',
    });
    if (sure) await workspaces.deleteWorkspace(id);
  };

  return (
    <section aria-labelledby="workspaces-heading" className="mb-4">
      <div className="flex items-center gap-2 pb-1.5">
        <h2 id="workspaces-heading" className="m-0 text-body-sm font-semibold text-text-secondary">{t('list.heading')}</h2>
        <span className="flex-1" />
        <button
          type="button"
          onClick={() => workspaces.openCreateDialog()}
          className="inline-flex items-center gap-1.5 rounded px-2 py-1 text-xs font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
        >
          <PlusIcon width={14} height={14} aria-hidden="true" />
          {t('shell:rail.newMultiFolder')}
        </button>
      </div>
      {listed.length === 0 ? (
        <p className="m-0 rounded-lg border border-dashed border-border-default px-4 py-3 text-sm text-text-secondary">{t('list.empty')}</p>
      ) : (
        <ul className="m-0 list-none rounded-lg border border-border-default p-0">
          {listed.map((workspace) => (
            <li key={workspace.id} className="flex items-center gap-2 border-b border-border-subtle last:border-b-0">
              <Link
                to={workspaceHref(workspace)}
                className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-3 py-2.5 hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
              >
                <WorkspaceGlyph size={20} projectCount={1 + workspace.linkedProjects.length} outline="rgb(var(--surface-base-rgb))" />
                <span className="min-w-0">
                  <span className="block truncate text-sm font-semibold text-text-primary">{workspace.name}</span>
                  <span className="mt-1 flex flex-wrap gap-1">
                    {projectsOfWorkspace(workspace).map((project) => (
                      <ProjectTag key={project.path} name={project.name} colorIndex={project.colorIndex} title={project.path} />
                    ))}
                  </span>
                </span>
              </Link>
              <button
                type="button"
                onClick={() => workspaces.openEditDialog(workspace.id)}
                aria-label={t('list.editLabel', { name: workspace.name })}
                title={t('list.edit')}
                className="grid h-8 w-8 shrink-0 place-items-center rounded text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                <PencilSquareIcon width={16} height={16} aria-hidden="true" />
              </button>
              <button
                type="button"
                onClick={() => void remove(workspace.id, workspace.name, workspace.mainProject)}
                aria-label={t('list.deleteLabel', { name: workspace.name })}
                title={t('list.delete')}
                className="me-2 grid h-8 w-8 shrink-0 place-items-center rounded text-text-secondary hover:bg-surface-hover hover:text-state-error-fg focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                <TrashIcon width={16} height={16} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {confirmDialog}
    </section>
  );
}
