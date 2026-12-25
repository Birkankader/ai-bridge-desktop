import { lazy, Suspense, useEffect, useMemo, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { PlusIcon } from '@heroicons/react/24/outline';
import { buildEnvironments, environmentHref, findCurrentEnvironment, type Environment } from '@/components/AppShell/environments';
import { Dialog } from '@/components/Dialog';
import { Select, type SelectOption } from '@/components/Select';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { useGone } from '@/hooks/useGone';
import { useProjectsList } from '@/hooks/useProjectsList';
import { useTranslation } from '@/i18n';
import { setPendingFirstMessage, type PendingFirstMessage } from '@/pages/ChatPage/ChatInput/composerEvents';
import { workingDirName, type JiraIssuePromptAnswer } from '@/shared';
import { useGitStates } from '@/workspaces/useGitStates';
import { LoadingStatus } from './BoardSkeletons';
import { FIELD } from './boardLook';
import { useIssue } from './useBoard';
import { messageOf, useWorkActions } from './useWork';
import { Button } from '@/components/Button';

/** The language the model writes the task in: the one the app is shown in. */
export function languageOf(locale: string | undefined): string | null {
  if (!locale) return null;
  try {
    return new Intl.DisplayNames(['en'], { type: 'language' }).of(locale) ?? null;
  } catch {
    return null;
  }
}

/** The answer's text and the pictures and files its message carries, for the new chat. */
export function firstMessageOf(workingDir: string, answer: JiraIssuePromptAnswer): PendingFirstMessage {
  const images: PendingFirstMessage['images'] = [];
  const files: PendingFirstMessage['files'] = [];
  for (const item of answer.attachments) {
    const fileName = item.attachment.filename || 'file';
    if (item.attach === 'image' && item.base64 && item.mimeType) {
      images.push({ fileName, mimeType: item.mimeType, base64: item.base64, size: Math.floor(item.base64.length * 3 / 4) });
    } else if (item.attach === 'file' && item.path) {
      files.push({ fileName, absolutePath: item.path, size: item.attachment.size });
    }
  }
  return { workingDir, text: answer.prompt, images, files };
}

type Stage = 'idle' | 'branch' | 'prompt';

/** The workspace dialog is loaded the first time a new environment is made here. */
const WorkspaceDialog = lazy(() => import('@/components/Workspaces/WorkspaceDialog').then(module => ({ default: module.WorkspaceDialog })));

/** How an environment reads in the list: its name, and its folders when it has several, else its path. */
function environmentLabel(environment: Environment, folders: (count: number) => string): string {
  return environment.linkedProjects.length > 0
    ? `${environment.name} · ${folders(environment.linkedProjects.length + 1)}`
    : `${environment.name} · ${environment.mainProject}`;
}

/**
 * Start a chat from an issue: pick the environment (a project folder, or one of several folders the
 * user made in the rail or makes here), optionally put it on the issue's branch
 * (`feature/KEY-123-summary`, made when it does not exist; in an environment of several folders also
 * the other folders the user leaves ticked), and open a new chat there that starts at once. Its first message is the task as the model wrote it from the issue, its comments and its
 * attachments, with the pictures and text files attached; when the model cannot be reached the
 * dialog says why and the user chooses to try again or to start with the issue's own text.
 */
export function StartWorkDialog({ issueKey, onClose }: { issueKey: string; onClose: () => void }) {
  const { t, i18n } = useTranslation('board');
  const navigate = useNavigate();
  const actions = useWorkActions();
  const issue = useIssue(issueKey);
  const here = useWorkingDirOrNull()?.workingDirectory ?? null;
  const { projects, projectMeta, favoritePaths, isLoading } = useProjectsList();
  const workspaces = useWorkspacesOrNull();
  const workspacesReady = workspaces?.status === 'ready';
  const windowWorkspaceId = workspaces?.windowWorkspace?.workspace.id ?? null;
  // The chosen environment's key (`w:<id>` or `p:<path>`).
  const [chosen, setChosen] = useState('');
  // The other folders of an environment the user unticked: they stay on the branch they are on.
  const [skipped, setSkipped] = useState<ReadonlySet<string>>(new Set());
  const [creating, setCreating] = useState(false);
  const [branch, setBranch] = useState('');
  const [useBranch, setUseBranch] = useState(true);
  const [stage, setStage] = useState<Stage>('idle');
  const [error, setError] = useState('');
  // The issue's own text, kept when the model did not write the task, for the user to choose.
  const [unwritten, setUnwritten] = useState<JiraIssuePromptAnswer | null>(null);
  const busy = stage !== 'idle';
  const closed = useGone();

  // The rail's environments in the rail's order: pinned first, then the most recently used.
  const environments = useMemo(() => buildEnvironments({
    projects,
    projectMeta,
    favoritePaths,
    workspaces: workspacesReady ? workspaces.visible : [],
    currentDir: null,
    currentWorkspaceId: null,
  }), [projects, projectMeta, favoritePaths, workspacesReady, workspaces?.visible]);
  const options = useMemo<SelectOption[]>(() => environments.map(environment => ({
    value: environment.key,
    label: environmentLabel(environment, count => t('start.folderCount', { count })),
  })), [environments, t]);
  const environment = environments.find(candidate => candidate.key === chosen) ?? null;
  const folder = environment?.mainProject ?? '';
  const others = environment?.linkedProjects ?? [];
  const git = useGitStates(environment ? [environment.mainProject, ...others] : []);

  // Where the issue was started before, else where this window is, else the first environment.
  const work = issue.data?.work ?? null;
  useEffect(() => {
    if (chosen || environments.length === 0) return;
    const before = work?.workspace
      ? environments.find(candidate => candidate.workspace?.id === work.workspace)
      : work?.workingDir ? findCurrentEnvironment(environments, work.workingDir, null) : null;
    const wanted = before ?? findCurrentEnvironment(environments, here, windowWorkspaceId);
    setChosen((wanted ?? environments[0]).key);
  }, [chosen, environments, work?.workspace, work?.workingDir, here, windowWorkspaceId]);
  useEffect(() => {
    if (!branch && issue.data) setBranch(work?.branch ?? issue.data.branch);
  }, [branch, issue.data, work?.branch]);

  const open = (place: Environment, answer: JiraIssuePromptAnswer) => {
    // The new chat's composer sends it once its own draft has loaded; an environment of several
    // folders opens with all of them.
    setPendingFirstMessage(firstMessageOf(place.mainProject, answer));
    navigate(environmentHref(place));
    onClose();
  };

  const writeAndOpen = async (place: Environment) => {
    setStage('prompt');
    const answer = await actions.writePrompt(issueKey, languageOf(i18n.language));
    if (closed.current) return;
    if (answer.written) {
      open(place, answer);
      return;
    }
    setUnwritten(answer);
    setError(t('start.notWritten', { error: answer.error ?? '' }));
    setStage('idle');
  };

  const start = async (event: FormEvent) => {
    event.preventDefault();
    if (!environment || busy) return;
    setError('');
    setUnwritten(null);
    const onBranch = useBranch && branch.trim() ? branch.trim() : null;
    const place = environment.workspace
      ? { workspace: environment.workspace.id, folders: onBranch ? others.filter(path => !skipped.has(path)) : [] }
      : undefined;
    try {
      setStage('branch');
      await actions.startWork(issueKey, folder, onBranch, place);
      if (closed.current) return;
      await writeAndOpen(environment);
    } catch (caught) {
      setError(messageOf(caught));
      setStage('idle');
    }
  };

  const tryAgain = async () => {
    if (busy || !environment) return;
    setError('');
    setUnwritten(null);
    try {
      await writeAndOpen(environment);
    } catch (caught) {
      setError(messageOf(caught));
      setStage('idle');
    }
  };

  const progress = stage === 'branch' ? t('start.switching') : stage === 'prompt' ? t('start.writing') : '';

  return (
    <Dialog label={t('start.label', { key: issueKey })} onClose={onClose} className="flex !max-h-full w-[min(520px,100%)] flex-col">
      <form onSubmit={start} className="board-dialog">
        <div className="board-dialog__head">
          <div className="min-w-0 flex-1">
            <h2 className="board-dialog__title">{t('start.title', { key: issueKey })}</h2>
            <p className="board-hint mt-1.5 !text-label !text-text-secondary">{t('start.hint')}</p>
          </div>
        </div>
        <div className="board-dialog__body space-y-4">
          <div className="space-y-1.5">
            <span className="board-label block">{t('start.folder')}</span>
            {options.length === 0
              ? isLoading
                ? <><LoadingStatus text={t('loading')} /><span className="board-skel h-8 w-full !rounded-lg" aria-hidden="true" /></>
                : <p className="text-base text-text-tertiary">{t('start.noFolders')}</p>
              : (
                <Select
                  value={chosen}
                  options={options}
                  onChange={value => { setChosen(value); setUnwritten(null); }}
                  ariaLabel={t('start.folder')}
                  searchPlaceholder={t('start.searchFolders')}
                  noMatchLabel={t('start.noFolders')}
                  className={`${FIELD} text-start`}
                />
              )}
            {workspaces && workspacesReady && (
              <Button variant="quiet" size="sm" disabled={busy} data-start-new-environment="" onClick={() => setCreating(true)}>
                <PlusIcon aria-hidden="true" className="h-3.5 w-3.5" />
                {t('start.newEnvironment')}
              </Button>
            )}
            <p className="board-hint">{t('start.environmentHint')}</p>
          </div>
          <div className="space-y-1.5">
            <label className="board-label flex items-center gap-2">
              <input type="checkbox" className="board-check" checked={useBranch} disabled={busy} onChange={event => { setUseBranch(event.target.checked); setUnwritten(null); }} />
              {t(others.length > 0 ? 'start.useBranchMain' : 'start.useBranch', { folder: workingDirName(folder) })}
            </label>
            <input
              value={branch}
              onChange={event => { setBranch(event.target.value); setUnwritten(null); }}
              disabled={!useBranch || busy}
              aria-label={t('start.branch')}
              spellCheck={false}
              dir="ltr"
              data-code=""
              className={FIELD}
            />
            <p className="board-hint">{t('start.branchHint')}</p>
            {others.length > 0 && (
              <fieldset className="m-0 space-y-1 border-0 p-0" disabled={!useBranch || busy} data-start-other-folders="">
                <legend className="board-label mb-1">{t('start.otherFolders')}</legend>
                {others.map(path => {
                  const current = git.get(path)?.branch;
                  return (
                    <label key={path} title={path} className="flex min-w-0 items-center gap-2 text-base">
                      <input
                        type="checkbox"
                        className="board-check"
                        checked={!skipped.has(path)}
                        onChange={event => {
                          const ticked = event.target.checked;
                          setSkipped(previous => {
                            const next = new Set(previous);
                            if (ticked) next.delete(path);
                            else next.add(path);
                            return next;
                          });
                          setUnwritten(null);
                        }}
                      />
                      <span className="shrink-0">{workingDirName(path)}</span>
                      {current && <span dir="ltr" data-code="" className="truncate text-label text-text-tertiary">{current}</span>}
                    </label>
                  );
                })}
              </fieldset>
            )}
          </div>
          {stage === 'prompt' && (
            <div className="space-y-1">
              <LoadingStatus text={progress} />
              <p className="board-hint">{t('start.writingHint')}</p>
            </div>
          )}
          {error && <p role="alert" className="board-note whitespace-pre-wrap px-3 py-2 text-base" data-tone="blocked">{error}</p>}
        </div>
        <div className="board-dialog__foot justify-end">
          <Button variant="quiet" size="lg" onClick={onClose}>{t('cancel')}</Button>
          {unwritten ? (
            <>
              <Button variant="quiet" size="lg" onClick={() => { if (environment) open(environment, unwritten); }}>{t('start.useIssueText')}</Button>
              <Button variant="primary" size="lg" onClick={() => { void tryAgain(); }}>{t('start.tryAgain')}</Button>
            </>
          ) : (
            <Button variant="primary" size="lg" type="submit" disabled={!environment || busy || !issue.data}>
              {busy ? progress : t('start.start')}
            </Button>
          )}
        </div>
      </form>
      {creating && workspaces && (
        <Suspense fallback={null}>
          <WorkspaceDialog
            request={{ mode: 'create', mainProject: folder || null }}
            onClose={() => setCreating(false)}
            onCreated={created => { setChosen(`w:${created.id}`); setSkipped(new Set()); setUnwritten(null); }}
          />
        </Suspense>
      )}
    </Dialog>
  );
}
