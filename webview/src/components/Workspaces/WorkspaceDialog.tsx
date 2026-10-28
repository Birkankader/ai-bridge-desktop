import { useCallback, useEffect, useId, useMemo, useRef, useState, type FormEvent } from 'react';
import { InformationCircleIcon, XMarkIcon, PlusIcon, ChevronDownIcon, FolderIcon } from '@heroicons/react/24/outline';
import { Dialog } from '@/components/Dialog';
import { ToggleSwitch } from '@/components/ToggleSwitch';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkspaces, type WorkspaceDialogRequest } from '@/contexts/WorkspacesContext';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { MessageType, isSameWorkingDir, workingDirName } from '@/shared';
import { cn } from '@/utils/cn';
import { buildCliCommand, shellForPath } from '@/workspaces/cliCommand';
import { buildProjects } from '@/workspaces/projectTags';
import { useGitStates } from '@/workspaces/useGitStates';
import { ProjectTag } from './ProjectTag';
import { WorkspaceGlyph } from './WorkspaceGlyph';

interface Props {
  request: WorkspaceDialogRequest;
  onClose: () => void;
}

const COPIED_FOR_MS = 2000;

/**
 * The workspace dialog (board 2C), for creating a workspace and, with the main
 * project fixed, for editing one.
 *
 * The projects are a list with one main project (where the chats live and the CLI
 * starts) and the linked ones; "Add a project" offers the known projects and the
 * folder dialog. Under it the same setup is written as the command line a
 * terminal user would type, since the CLI is the reference interface.
 */
export function WorkspaceDialog({ request, onClose }: Props) {
  const { t } = useTranslation('workspaces');
  const { send } = useBridgeContext();
  const workspaces = useWorkspaces();
  const known = useProjectsList(true);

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
  const [adding, setAdding] = useState(false);
  const [cliOpen, setCliOpen] = useState(true);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmingDelete, setConfirmingDelete] = useState(false);

  const nameRef = useRef<HTMLInputElement>(null);
  const cancelDeleteRef = useRef<HTMLButtonElement>(null);
  const copyTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const ids = { name: useId(), cli: useId(), add: useId(), switchLabel: useId(), rule: useId() };

  useEffect(() => () => clearTimeout(copyTimer.current), []);

  // A workspace started from no project in particular begins with the most recently used one.
  const recent = useMemo(
    () => [...known.projects].sort((a, b) => new Date(b.lastModified).getTime() - new Date(a.lastModified).getTime()),
    [known.projects],
  );
  useEffect(() => {
    if (!editing && !mainPath && recent.length > 0) setMainPath(recent[0].path);
  }, [editing, mainPath, recent]);

  /** The projects in the order the workspace will keep them: the main one first. */
  const ordered = useMemo(() => buildProjects(mainPath ? [mainPath, ...others] : others), [mainPath, others]);
  const linked = ordered.filter((project) => !project.isMain).map((project) => project.path);
  const git = useGitStates(ordered.map((project) => project.path));

  const addable = recent.filter((project) => !ordered.some((member) => isSameWorkingDir(member.path, project.path)));
  const cliCommand = mainPath
    ? buildCliCommand({ mainProject: mainPath, linkedProjects: linked, readLinkedClaudeMd: readClaudeMd })
    : '';

  const trimmed = name.trim();
  const problem = !trimmed ? t('dialog.needName') : linked.length === 0 ? t('dialog.needLinked') : null;

  const addProject = (path: string) => {
    if (!ordered.some((member) => isSameWorkingDir(member.path, path))) setOthers((current) => [...current, path]);
    setAdding(false);
  };

  const removeProject = (path: string) => setOthers((current) => current.filter((other) => !isSameWorkingDir(other, path)));

  /** Another project becomes the main one; the one that was main joins the linked projects. */
  const chooseMain = (path: string) => {
    if (isSameWorkingDir(path, mainPath)) return;
    setOthers((current) => [...(mainPath ? [mainPath] : []), ...current.filter((other) => !isSameWorkingDir(other, path))]);
    setMainPath(path);
  };

  const pickFolder = async () => {
    try {
      const answer = await send<{ path?: string | null }>(MessageType.OPEN_FOLDER_DIALOG, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
      const picked = answer?.path;
      if (typeof picked === 'string' && picked.length > 0) addProject(picked.replace(/\/+$/, '') || picked);
    } catch (failure) {
      console.error('[WorkspaceDialog] Folder dialog failed:', failure);
    }
  };

  const copyCommand = async () => {
    try {
      await navigator.clipboard.writeText(cliCommand);
    } catch {
      return;
    }
    setCopied(true);
    clearTimeout(copyTimer.current);
    copyTimer.current = setTimeout(() => setCopied(false), COPIED_FOR_MS);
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
    else if (adding) setAdding(false);
    else onClose();
  }, [confirmingDelete, adding, onClose]);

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
          <WorkspaceGlyph size={30} projectCount={ordered.length} outline="rgb(var(--surface-raised-rgb))" className="mt-0.5" />
          <div>
            <h2 className="m-0 font-prose text-[1.6923rem] font-semibold leading-tight">{title}</h2>
            <p className="m-0 mt-1 text-[1.0769rem] leading-normal text-text-secondary">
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
            <label htmlFor={ids.name} className="text-[1rem] font-semibold">{t('dialog.nameLabel')}</label>
            <input
              ref={nameRef}
              id={ids.name}
              type="text"
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder={t('dialog.namePlaceholder')}
              autoComplete="off"
              className="h-[38px] w-full rounded-[9px] border border-border-strong bg-surface-raised px-3 text-[1.1538rem] text-text-primary placeholder:text-text-tertiary focus:border-border-focus focus:outline-none"
            />
          </div>

          <fieldset className="m-0 flex min-w-0 flex-col gap-1.5 border-0 p-0">
            <legend className="mb-1.5 p-0 text-[1rem] font-semibold">{t('dialog.projectsLabel')}</legend>
            <ul className="m-0 list-none rounded-xl border border-border-default p-0">
              {ordered.map((project) => {
                const state = git.get(project.path);
                return (
                  <li key={project.path} className="grid grid-cols-[minmax(0,1fr)_auto_32px] items-center gap-3 border-b border-border-subtle py-[11px] pe-2.5 ps-3.5">
                    <span className="flex min-w-0 flex-col gap-[5px]">
                      <span className="flex flex-wrap items-center gap-2">
                        <ProjectTag name={project.name} colorIndex={project.colorIndex} />
                        {project.isMain ? (
                          <span className="text-[0.923rem] font-semibold text-accent-primary-hover">{t('dialog.main')}</span>
                        ) : (
                          <span className="text-[0.923rem] font-semibold text-text-secondary">{t('dialog.linked')}</span>
                        )}
                        {state?.branch && (
                          <span className="inline-flex items-center gap-1 text-[0.923rem] text-text-secondary">
                            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" aria-hidden="true">
                              <circle cx="5" cy="4" r="1.6" /><circle cx="5" cy="12" r="1.6" /><circle cx="11" cy="6" r="1.6" />
                              <path d="M5 5.6v4.8M11 7.6c0 2-2 2.4-6 3" />
                            </svg>
                            {state.branch}
                          </span>
                        )}
                      </span>
                      <span dir="ltr" title={project.path} className="truncate font-mono text-[0.923rem] text-text-secondary">{project.path}</span>
                    </span>
                    {!editing && ordered.length > 1 ? (
                      <label className="inline-flex items-center gap-1.5 whitespace-nowrap text-[1rem]">
                        <input
                          type="radio"
                          name={`${ids.name}-main`}
                          checked={project.isMain}
                          onChange={() => chooseMain(project.path)}
                          className="m-0 h-4 w-4 accent-[#1F6B57]"
                        />
                        {t('dialog.mainChoice')}
                      </label>
                    ) : (
                      <span aria-hidden="true" />
                    )}
                    {project.isMain ? (
                      <span aria-hidden="true" />
                    ) : (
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
                  </li>
                );
              })}
              <li>
                <button
                  type="button"
                  aria-expanded={adding}
                  aria-controls={adding ? ids.add : undefined}
                  onClick={() => setAdding((open) => !open)}
                  className="flex w-full items-center gap-2 rounded-b-xl px-3.5 py-2.5 text-start text-[1.0385rem] font-semibold text-accent-primary-hover hover:bg-accent-primary-subtle focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
                >
                  <PlusIcon width={16} height={16} aria-hidden="true" />
                  {t('dialog.addProject')}
                  <span className="ms-auto text-[0.9615rem] font-normal text-text-secondary">{t('dialog.addProjectHint')}</span>
                </button>
                {adding && (
                  <div id={ids.add} className="border-t border-border-subtle">
                    <ul className="m-0 max-h-48 list-none overflow-y-auto p-0" aria-label={t('dialog.knownProjects')}>
                      {addable.length === 0 && (
                        <li className="px-3.5 py-2.5 text-[0.9615rem] text-text-secondary">{t('dialog.noOtherProjects')}</li>
                      )}
                      {addable.map((project) => (
                        <li key={project.path}>
                          <button
                            type="button"
                            onClick={() => addProject(project.path)}
                            className="flex w-full min-w-0 flex-col items-start gap-px px-3.5 py-2 text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
                          >
                            <span className="text-[1.0385rem] font-semibold">{project.name || workingDirName(project.path)}</span>
                            <span dir="ltr" className="max-w-full truncate font-mono text-[0.923rem] text-text-secondary">{project.path}</span>
                          </button>
                        </li>
                      ))}
                    </ul>
                    <button
                      type="button"
                      onClick={() => void pickFolder()}
                      className="flex w-full items-center gap-2 border-t border-border-subtle px-3.5 py-2.5 text-start text-[1.0385rem] font-semibold hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
                    >
                      <FolderIcon width={16} height={16} aria-hidden="true" />
                      {t('dialog.pickFolder')}
                    </button>
                  </div>
                )}
              </li>
            </ul>
          </fieldset>

          <p id={ids.rule} className="m-0 flex items-start gap-2.5 text-[1rem] leading-normal text-text-secondary">
            <InformationCircleIcon width={16} height={16} aria-hidden="true" className="mt-0.5 shrink-0" />
            <span>{t('dialog.rule')}</span>
          </p>

          <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-4 rounded-xl border border-border-default px-3.5 py-3">
            <div>
              <b id={ids.switchLabel} className="block text-[1.0385rem] font-semibold">{t('dialog.claudeMdTitle')}</b>
              <span className="text-[0.9615rem] text-text-secondary">{t('dialog.claudeMdHint')}</span>
            </div>
            <ToggleSwitch checked={readClaudeMd} onChange={setReadClaudeMd} ariaLabel={t('dialog.claudeMdTitle')} />
          </div>

          <div className="overflow-hidden rounded-xl border border-border-default">
            <div className="flex items-center gap-2 pe-2.5">
              <button
                type="button"
                aria-expanded={cliOpen}
                aria-controls={ids.cli}
                onClick={() => setCliOpen((open) => !open)}
                className="flex flex-1 items-center gap-2 px-3.5 py-2.5 text-start text-[1.0385rem] font-semibold hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
              >
                <ChevronDownIcon width={14} height={14} aria-hidden="true" className={cn('transition-transform', !cliOpen && '-rotate-90 rtl:rotate-90')} />
                {t('dialog.cliToggle')}
              </button>
              <button
                type="button"
                onClick={() => void copyCommand()}
                disabled={!cliCommand}
                className="h-[26px] rounded-[7px] border border-border-default bg-surface-raised px-2.5 text-[0.9615rem] font-semibold hover:bg-surface-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {copied ? t('dialog.cliCopied') : t('dialog.cliCopy')}
              </button>
              <span role="status" className="sr-only">{copied ? t('dialog.cliCopied') : ''}</span>
            </div>
            {cliOpen && (
              <div id={ids.cli}>
                <pre dir="ltr" className="m-0 overflow-x-auto whitespace-pre-wrap break-all border-t border-border-subtle bg-surface-hover px-3.5 py-3 font-mono text-[0.923rem] leading-[1.7]">
                  <span className="text-text-secondary"># {mainPath && shellForPath(mainPath) === 'powershell' ? t('dialog.cliShellPowerShell') : t('dialog.cliShellSh')}{'\n'}</span>
                  <code data-testid="workspace-cli">{cliCommand}</code>
                </pre>
                <p className="m-0 bg-surface-hover px-3.5 pb-2.5 text-[0.9615rem] text-text-secondary">{t('dialog.cliNote')}</p>
              </div>
            )}
          </div>
        </div>

        {error && <p role="alert" className="m-0 px-[22px] pt-3 text-[1rem] text-state-error-fg">{error}</p>}

        {confirmingDelete && existing ? (
          <div className="mt-3.5 flex flex-col gap-3 border-t border-border-subtle px-[22px] pb-[18px] pt-4" role="group" aria-label={t('dialog.deleteConfirmTitle', { name: existing.name })}>
            <div>
              <p className="m-0 text-[1.0769rem] font-semibold">{t('dialog.deleteConfirmTitle', { name: existing.name })}</p>
              <p className="m-0 mt-1 text-[1rem] text-text-secondary">
                {t('dialog.deleteConfirmBody', { project: workingDirName(existing.mainProject) })}
              </p>
            </div>
            <div className="flex justify-end gap-2">
              <button
                ref={cancelDeleteRef}
                type="button"
                autoFocus
                onClick={() => setConfirmingDelete(false)}
                className="h-[34px] rounded-[9px] border border-border-default bg-surface-raised px-3.5 text-[1rem] font-semibold hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('dialog.deleteCancel')}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => void remove()}
                className="h-[34px] rounded-[9px] bg-state-error-fg px-3.5 text-[1rem] font-semibold text-text-inverse hover:opacity-90 disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('dialog.deleteConfirm')}
              </button>
            </div>
          </div>
        ) : (
          <div className="mt-3.5 flex items-center gap-2 border-t border-border-subtle px-[22px] pb-[18px] pt-4">
            {existing ? (
              <button
                type="button"
                onClick={() => setConfirmingDelete(true)}
                className="h-[34px] rounded-[9px] px-2 text-[1rem] font-semibold text-state-error-fg hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
              >
                {t('dialog.delete')}
              </button>
            ) : (
              <span className="text-[0.9615rem] text-text-secondary" aria-live="polite">
                {problem && trimmed ? problem : t('dialog.summary', { count: ordered.length })}
              </span>
            )}
            <span className="flex-1" />
            <button
              type="button"
              onClick={onClose}
              className="h-[34px] rounded-[9px] border border-border-default bg-surface-raised px-3.5 text-[1rem] font-semibold hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            >
              {t('dialog.cancel')}
            </button>
            <button
              type="submit"
              disabled={busy || problem !== null}
              title={problem ?? undefined}
              className="h-[34px] rounded-[9px] bg-accent-primary px-3.5 text-[1rem] font-semibold text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
            >
              {editing ? t('dialog.save') : t('dialog.create')}
            </button>
          </div>
        )}
      </form>
    </Dialog>
  );
}
