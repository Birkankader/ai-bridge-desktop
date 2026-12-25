import { useCallback, useEffect, useId, useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react';
import { InformationCircleIcon, XMarkIcon, PlusIcon, FolderIcon } from '@heroicons/react/24/outline';
import { Dialog } from '@/components/Dialog';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkspaces, type WorkspaceDialogRequest } from '@/contexts/WorkspacesContext';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { MessageType, isSameWorkingDir, workingDirName } from '@/shared';
import { buildProjects } from '@/workspaces/projectTags';
import type { Workspace, WorkspaceProject } from '@/workspaces/types';
import { useGitStates } from '@/workspaces/useGitStates';
import { ProjectTag } from './ProjectTag';
import { WorkspaceGlyph } from './WorkspaceGlyph';
import { Button } from '@/components/Button';

interface Props {
  request: WorkspaceDialogRequest;
  onClose: () => void;
  /** A new workspace was made (not an edit): for an opener that goes on with it, such as the Board's start dialog. */
  onCreated?: (workspace: Workspace) => void;
}

/** Which of the two project choosers is open: the one under the main project, or the one under the linked projects. */
type Chooser = 'main' | 'linked';

/**
 * The workspace dialog (board 2C), for creating a workspace and, with the main
 * project fixed, for editing one.
 *
 * The main project (where the chats live and the CLI starts) is a field of its
 * own, with the rule about it right under its label; the linked projects are a
 * list below it. Both are chosen the same way: from the known projects or from
 * the folder dialog. A workspace starts with the project the dialog was opened
 * from, or with none, and cannot be created before a main project is chosen: a
 * guess would be wrong whenever the user is thinking of another project.
 */
export function WorkspaceDialog({ request, onClose, onCreated }: Props) {
  const { t } = useTranslation('workspaces');
  const { send } = useBridgeContext();
  const workspaces = useWorkspaces();
  const known = useProjectsList();

  const editing = request.mode === 'edit';
  const existing = request.mode === 'edit'
    ? workspaces.workspaces.find((workspace) => workspace.id === request.workspaceId) ?? null
    : null;

  // The workspace this dialog edits is gone (deleted from another window): nothing left to edit.
  useEffect(() => {
    if (editing && !existing) onClose();
  }, [editing, existing, onClose]);

  const [name, setName] = useState(existing?.name ?? '');
  const [mainPath, setMainPath] = useState(existing?.mainProject ?? (request.mode === 'create' ? request.mainProject ?? '' : ''));
  const [others, setOthers] = useState<string[]>(existing?.linkedProjects ?? []);
  const [readClaudeMd, setReadClaudeMd] = useState(existing?.readLinkedClaudeMd ?? true);
  const [chooser, setChooser] = useState<Chooser | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  const nameRef = useRef<HTMLInputElement>(null);
  const mainButton = useRef<HTMLButtonElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const deleteButton = useRef<HTMLButtonElement>(null);
  const ids = { name: useId(), mainChooser: useId(), linkedChooser: useId(), switchLabel: useId(), rule: useId() };

  /** The known projects, the most recently used first. */
  const recent = useMemo(
    () => [...known.projects].sort((a, b) => new Date(b.lastModified).getTime() - new Date(a.lastModified).getTime()),
    [known.projects],
  );

  /** The projects in the order the workspace will keep them: the main one first. */
  const projects = useMemo(() => buildProjects(mainPath ? [mainPath, ...others] : others), [mainPath, others]);
  // Without a main project the list holds only linked ones, whatever `isMain` says of its first entry.
  const mainProject = mainPath ? projects[0] : null;
  const linkedProjects = mainPath ? projects.slice(1) : projects;
  const linked = linkedProjects.map((project) => project.path);
  const git = useGitStates(projects.map((project) => project.path));

  // A project that is chosen or removed, and a deletion that is not confirmed, take the pressed button
  // away with them: the keyboard goes on at the button that stays.
  const linkedCount = linkedProjects.length;
  const before = useRef({ chooser, linkedCount, confirmingDelete });
  useEffect(() => {
    const was = before.current;
    before.current = { chooser, linkedCount, confirmingDelete };
    if (document.activeElement !== document.body) return;
    if (was.confirmingDelete && !confirmingDelete) deleteButton.current?.focus();
    else if (was.chooser === 'main' && !chooser) mainButton.current?.focus();
    else if ((was.chooser === 'linked' && !chooser) || linkedCount < was.linkedCount) addButton.current?.focus();
  }, [chooser, linkedCount, confirmingDelete]);

  const isMember = (path: string) => projects.some((member) => isSameWorkingDir(member.path, path));
  /** What the main chooser offers: every known project but the current main one (a linked one may become main). */
  const mainChoices = recent.filter((project) => !mainPath || !isSameWorkingDir(project.path, mainPath));
  /** What the linked chooser offers: the known projects that are not in the workspace yet. */
  const linkChoices = recent.filter((project) => !isMember(project.path));

  const trimmed = name.trim();
  const problem = !trimmed
    ? t('dialog.needName')
    : !mainPath
      ? t('dialog.needMain')
      // An environment that exists may come down to one folder; a new one is made for several.
      : !existing && linked.length === 0
        ? t('dialog.needLinked')
        : null;

  const toggleChooser = (which: Chooser) => setChooser((open) => (open === which ? null : which));

  const addProject = (path: string) => {
    if (!isMember(path)) setOthers((current) => [...current, path]);
    setChooser(null);
  };

  const removeProject = (path: string) => setOthers((current) => current.filter((other) => !isSameWorkingDir(other, path)));

  /** [path] becomes the main project, leaving the linked ones if it was among them. The old main project is replaced, not linked. */
  const chooseMain = (path: string) => {
    setOthers((current) => current.filter((other) => !isSameWorkingDir(other, path)));
    setMainPath(path);
    setChooser(null);
  };

  const pickFolder = async (onPick: (path: string) => void) => {
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const picked = answer?.path;
      if (typeof picked === 'string' && picked.length > 0) onPick(picked.replace(/\/+$/, '') || picked);
    } catch (failure) {
      console.error('[WorkspaceDialog] Folder dialog failed:', failure);
    }
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || problem) return;
    setBusy(true);
    setError(null);
    const result = existing
      ? await workspaces.updateWorkspace({
          id: existing.id,
          ...(trimmed !== existing.name ? { name: trimmed } : {}),
          linkedProjects: linked,
          readLinkedClaudeMd: readClaudeMd,
        })
      : await workspaces.createWorkspace({
          name: trimmed,
          mainProject: mainPath,
          linkedProjects: linked,
          readLinkedClaudeMd: readClaudeMd,
        });
    setBusy(false);
    if (result.ok) {
      if (!existing) onCreated?.(result.workspace);
      onClose();
      return;
    }
    setError(result.unsupported ? t('dialog.unsupported') : result.error || t('dialog.errorFallback'));
  };

  const remove = async () => {
    if (!existing || busy) return;
    setBusy(true);
    const result = await workspaces.deleteWorkspace(existing.id);
    setBusy(false);
    if (result.ok) {
      onClose();
      return;
    }
    setConfirmingDelete(false);
    setError(result.unsupported ? t('dialog.unsupported') : result.error || t('dialog.errorFallback'));
  };

  const onEscape = useCallback(() => {
    if (confirmingDelete) setConfirmingDelete(false);
    else if (chooser) setChooser(null);
    else onClose();
  }, [confirmingDelete, chooser, onClose]);

  const title = editing ? t('dialog.editTitle') : t('dialog.createTitle');

  return (
    <Dialog
      label={title}
      onClose={onClose}
      onEscape={onEscape}
      initialFocus={nameRef}
      className="flex w-[min(600px,calc(100vw-2rem))] flex-col overflow-hidden rounded-2xl border border-border-default bg-surface-raised text-text-primary shadow-2xl"
    >
      <form onSubmit={(event) => void submit(event)} className="flex min-h-0 flex-col" aria-describedby={ids.rule}>
        <div className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-start gap-3.5 px-[22px] pb-1.5 pt-[22px]">
          <WorkspaceGlyph size={30} projectCount={projects.length} outline="rgb(var(--surface-raised-rgb))" className="mt-0.5" />
          <div>
            <h2 className="m-0 font-prose text-display-lg font-semibold leading-tight">{title}</h2>
            <p className="m-0 mt-1 text-title leading-normal text-text-secondary">
              {editing ? t('dialog.editPurpose') : t('dialog.purpose')}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t('dialog.close')}
            title={t('dialog.close')}
            className="grid h-8 w-8 place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            <XMarkIcon width={16} height={16} aria-hidden="true" />
          </button>
        </div>

        <div className="flex min-h-0 flex-col gap-4 overflow-y-auto px-[22px] pb-1 pt-3.5">
          <div className="flex flex-col gap-1.5">
            <label htmlFor={ids.name} className="text-body font-semibold">{t('dialog.nameLabel')}</label>
            <input
              ref={nameRef}
              id={ids.name}
              type="text"
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder={t('dialog.namePlaceholder')}
              autoComplete="off"
              className="h-[38px] w-full rounded-[9px] border border-border-strong bg-surface-raised px-3 text-heading text-text-primary placeholder:text-text-tertiary focus:border-border-focus focus:outline-none"
            />
          </div>

          <fieldset className="m-0 flex min-w-0 flex-col gap-2 border-0 p-0">
            <legend className="mb-1.5 p-0 text-body font-semibold">{t('dialog.main')}</legend>
            <p id={ids.rule} className="m-0 flex items-start gap-2.5 text-body leading-normal text-text-secondary">
              <InformationCircleIcon width={16} height={16} aria-hidden="true" className="mt-0.5 shrink-0" />
              <span>{t('dialog.rule')}</span>
            </p>
            <div className="overflow-hidden rounded-xl border border-border-default">
              {mainProject ? (
                <ProjectRow
                  project={mainProject}
                  branch={git.get(mainProject.path)?.branch}
                  trailing={editing ? undefined : (
                    <button
                      ref={mainButton}
                      type="button"
                      aria-expanded={chooser === 'main'}
                      aria-controls={chooser === 'main' ? ids.mainChooser : undefined}
                      onClick={() => toggleChooser('main')}
                      className="h-8 rounded-lg px-2.5 text-body font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
                    >
                      {t('dialog.changeMain')}
                    </button>
                  )}
                />
              ) : (
                <button
                  ref={mainButton}
                  type="button"
                  aria-expanded={chooser === 'main'}
                  aria-controls={chooser === 'main' ? ids.mainChooser : undefined}
                  onClick={() => toggleChooser('main')}
                  className="flex w-full items-center gap-2 px-3.5 py-2.5 text-start text-title font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
                >
                  <PlusIcon width={16} height={16} aria-hidden="true" />
                  {t('dialog.chooseMain')}
                  <span className="ms-auto text-body-sm font-normal text-text-secondary">{t('dialog.addProjectHint')}</span>
                </button>
              )}
              {chooser === 'main' && (
                <ProjectChooser
                  id={ids.mainChooser}
                  choices={mainChoices}
                  onPick={chooseMain}
                  onPickFolder={() => void pickFolder(chooseMain)}
                />
              )}
            </div>
          </fieldset>

          <fieldset className="m-0 flex min-w-0 flex-col gap-2 border-0 p-0">
            <legend className="mb-1.5 p-0 text-body font-semibold">{t('dialog.linkedLabel')}</legend>
            <div className="overflow-hidden rounded-xl border border-border-default">
              <ul className="m-0 list-none p-0">
                {linkedProjects.map((project) => (
                  <li key={project.path} className="border-b border-border-subtle">
                    <ProjectRow
                      project={project}
                      branch={git.get(project.path)?.branch}
                      trailing={(
                        <button
                          type="button"
                          onClick={() => removeProject(project.path)}
                          aria-label={t('dialog.removeProject', { project: project.name })}
                          title={t('dialog.removeProject', { project: project.name })}
                          className="grid h-8 w-8 place-items-center rounded-lg text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
                        >
                          <XMarkIcon width={14} height={14} aria-hidden="true" />
                        </button>
                      )}
                    />
                  </li>
                ))}
                <li>
                  <button
                    ref={addButton}
                    type="button"
                    aria-expanded={chooser === 'linked'}
                    aria-controls={chooser === 'linked' ? ids.linkedChooser : undefined}
                    onClick={() => toggleChooser('linked')}
                    className="flex w-full items-center gap-2 px-3.5 py-2.5 text-start text-title font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
                  >
                    <PlusIcon width={16} height={16} aria-hidden="true" />
                    {t('dialog.addProject')}
                    <span className="ms-auto text-body-sm font-normal text-text-secondary">{t('dialog.addProjectHint')}</span>
                  </button>
                  {chooser === 'linked' && (
                    <ProjectChooser
                      id={ids.linkedChooser}
                      choices={linkChoices}
                      onPick={addProject}
                      onPickFolder={() => void pickFolder(addProject)}
                    />
                  )}
                </li>
              </ul>
            </div>
          </fieldset>

          <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-4 rounded-xl border border-border-default px-3.5 py-3">
            <div>
              <b id={ids.switchLabel} className="block text-title font-semibold">{t('dialog.claudeMdTitle')}</b>
              <span className="text-body-sm text-text-secondary">{t('dialog.claudeMdHint')}</span>
            </div>
            <ToggleSwitch checked={readClaudeMd} onChange={setReadClaudeMd} ariaLabel={t('dialog.claudeMdTitle')} />
          </div>
        </div>

        {error && <p role="alert" className="m-0 px-[22px] pt-3 text-body text-state-error-fg">{error}</p>}

        {confirmingDelete && existing ? (
          <div className="mt-3.5 flex flex-col gap-3 border-t border-border-subtle px-[22px] pb-[18px] pt-4" role="group" aria-label={t('dialog.deleteConfirmTitle', { name: existing.name })}>
            <div>
              <p className="m-0 text-title font-semibold">{t('dialog.deleteConfirmTitle', { name: existing.name })}</p>
              <p className="m-0 mt-1 text-body text-text-secondary">
                {t('dialog.deleteConfirmBody', { project: workingDirName(existing.mainProject) })}
              </p>
            </div>
            <div className="flex justify-end gap-2">
              <Button variant="line" size="lg"
                autoFocus
                onClick={() => setConfirmingDelete(false)}
              >
                {t('dialog.deleteCancel')}
              </Button>
              <Button variant="danger" size="lg"
                disabled={busy}
                onClick={() => void remove()}
              >
                {t('dialog.deleteConfirm')}
              </Button>
            </div>
          </div>
        ) : (
          <div className="mt-3.5 flex items-center gap-2 border-t border-border-subtle px-[22px] pb-[18px] pt-4">
            {existing ? (
              <button
                ref={deleteButton}
                type="button"
                onClick={() => setConfirmingDelete(true)}
                className="h-[34px] rounded-[9px] px-2 text-body font-semibold text-state-error-fg hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('dialog.delete')}
              </button>
            ) : (
              <span className="text-body-sm text-text-secondary" aria-live="polite">
                {problem && trimmed ? problem : t('dialog.summary', { count: projects.length })}
              </span>
            )}
            <span className="flex-1" />
            <Button variant="line" size="lg"
              onClick={onClose}
            >
              {t('dialog.cancel')}
            </Button>
            <Button variant="primary" size="lg"
              type="submit"
              disabled={busy || problem !== null}
              title={problem ?? undefined}
            >
              {editing ? t('dialog.save') : t('dialog.create')}
            </Button>
          </div>
        )}
      </form>
    </Dialog>
  );
}

interface ProjectRowProps {
  project: WorkspaceProject;
  /** The project's git branch, when the backend could say it. */
  branch?: string | null;
  /** The row's one action at its end: remove, change; none for a project that is fixed. */
  trailing?: ReactNode;
}

/** One project of the workspace: its tag, its git branch and its path, with [trailing] at the end. */
function ProjectRow({ project, branch, trailing }: ProjectRowProps) {
  return (
    <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-3 py-[11px] pe-2.5 ps-3.5">
      <span className="flex min-w-0 flex-col gap-[5px]">
        <span className="flex flex-wrap items-center gap-2">
          <ProjectTag name={project.name} colorIndex={project.colorIndex} />
          {branch && (
            <span className="inline-flex items-center gap-1 text-label text-text-secondary">
              <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
                <circle cx="5" cy="4" r="1.6" /><circle cx="5" cy="12" r="1.6" /><circle cx="11" cy="6" r="1.6" />
                <path d="M5 5.6v4.8M11 7.6c0 2-2 2.4-6 3" />
              </svg>
              {branch}
            </span>
          )}
        </span>
        <span dir="ltr" title={project.path} className="truncate font-mono text-label text-text-secondary">{project.path}</span>
      </span>
      {trailing}
    </div>
  );
}

interface ProjectChooserProps {
  id: string;
  /** The known projects to offer, in the order to list them. */
  choices: ReadonlyArray<{ name: string; path: string }>;
  onPick: (path: string) => void;
  onPickFolder: () => void;
}

/** The known projects and "Choose a folder…", opened under a row: the same chooser for the main project and the linked ones. */
function ProjectChooser({ id, choices, onPick, onPickFolder }: ProjectChooserProps) {
  const { t } = useTranslation('workspaces');
  return (
    <div id={id} className="border-t border-border-subtle">
      <ul className="m-0 max-h-48 list-none overflow-y-auto p-0" aria-label={t('dialog.knownProjects')}>
        {choices.length === 0 && (
          <li className="px-3.5 py-2.5 text-body-sm text-text-secondary">{t('dialog.noOtherProjects')}</li>
        )}
        {choices.map((project) => (
          <li key={project.path}>
            <button
              type="button"
              onClick={() => onPick(project.path)}
              className="flex w-full min-w-0 flex-col items-start gap-px px-3.5 py-2 text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
            >
              <span className="text-title font-semibold">{project.name || workingDirName(project.path)}</span>
              <span dir="ltr" className="max-w-full truncate font-mono text-label text-text-secondary">{project.path}</span>
            </button>
          </li>
        ))}
      </ul>
      <button
        type="button"
        onClick={onPickFolder}
        className="flex w-full items-center gap-2 border-t border-border-subtle px-3.5 py-2.5 text-start text-title font-semibold hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
      >
        <FolderIcon width={16} height={16} aria-hidden="true" />
        {t('dialog.pickFolder')}
      </button>
    </div>
  );
}
