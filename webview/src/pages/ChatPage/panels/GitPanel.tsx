import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ArrowPathIcon, ArrowsPointingOutIcon, MinusIcon, PlusIcon } from '@heroicons/react/20/solid';
import { getAdapter } from '@/adapters';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { announceGitTreeMoved, useGitStatus } from '@/components/ReviewSheet/useGitStatus';
import { useTranslation } from '@/i18n';
import {
  MessageType,
  type GitActionAnswer,
  type GitCommit,
  type GitCommitMessageAnswer,
  type GitFileStatus,
  type GitReview,
  type GitReviewAnswer,
} from '@/shared';
import { GitReviewResult } from './GitReviewResult';
import { takeChangesAction, useChangesDockRequest } from '../changes/changesDock';
import { openChangeExplanation } from '../summary/changeExplanation';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';

/** The diff brings the review's diff model; a chat that opens the panel to commit may never need it. */
const GitFileDiff = lazy(() => import('@/components/ReviewSheet/GitFileDiff').then((module) => ({ default: module.GitFileDiff })));

const GitHistory = lazy(() => import('./GitHistory').then((module) => ({ default: module.GitHistory })));
const GitCommitView = lazy(() => import('./GitHistory').then((module) => ({ default: module.GitCommitView })));

/** A hook suite or a push can take minutes, and a credential window waits on the user. */
const ACTION_TIMEOUT = 610_000;
/** The core gives the model two minutes. */
const MESSAGE_TIMEOUT = 125_000;
/** The core gives a review five minutes. */
const REVIEW_TIMEOUT = 310_000;

type Action = 'stage' | 'unstage' | 'commit' | 'push' | 'pr' | 'message' | 'review';

/** The files as `git status` splits them: what the next commit holds, and everything else. */
export function splitGitFiles(files: readonly GitFileStatus[]): { staged: GitFileStatus[]; unstaged: GitFileStatus[] } {
  return {
    staged: files.filter((file) => file.kind === 'changed' && file.index !== '.'),
    unstaged: files.filter((file) => file.kind !== 'changed' || file.worktree !== '.'),
  };
}

const fieldClass = 'w-full rounded-md border border-border-default bg-surface-raised px-2 py-1 text-label text-text-primary outline-none focus:border-border-focus';

/**
 * The Git views of the Changes tab: `changes` is the branch, the changed files staged and not, a
 * commit message, and Commit, Push and Create PR; `history` is the branch's commits, each with what
 * it changed.
 *
 * Reads only when it comes on screen ([open]) and after an action; it does not watch the
 * repository. Every action is the user's click on the user's own `git` or `gh`, and what fails is
 * shown in the tool's own words. Nothing that could lose work is here: no discard, no hard reset,
 * no force. It stays mounted while another view is shown, so a message half written is still there.
 *
 * The summary beside the chat can ask for one of its actions (`changesDock`): it is done once the
 * folder's status is there.
 */
export function GitPanel({ open, tab, onExpand }: { open: boolean; tab: 'changes' | 'history'; onExpand: (path?: string) => void }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const sessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const projects = useChatWorkspace()?.projects ?? [];
  const [picked, setPicked] = useState<string | null>(null);
  const folder = picked ?? workingDir;
  const { answer, loading, reload } = useGitStatus(folder, open);

  const [busy, setBusy] = useState<Action | null>(null);
  const [message, setMessage] = useState('');
  const [output, setOutput] = useState<{ text: string; failed: boolean } | null>(null);
  const [viewing, setViewing] = useState<string | null>(null);
  const [diffVersion, setDiffVersion] = useState(0);
  const [prOpen, setPrOpen] = useState(false);
  const [prTitle, setPrTitle] = useState('');
  const [prBody, setPrBody] = useState('');
  const [prUrl, setPrUrl] = useState<string | null>(null);
  const [review, setReview] = useState<GitReview | null>(null);
  const [commitShown, setCommitShown] = useState<GitCommit | null>(null);

  // A chat in another project starts over; a commit message written for one is not for the other.
  useEffect(() => {
    setPicked(null);
  }, [workingDir]);
  useEffect(() => {
    setViewing(null);
    setOutput(null);
    setPrUrl(null);
    setReview(null);
    setCommitShown(null);
  }, [folder]);

  const root = answer?.status === 'ok' && answer.repository ? answer.root ?? null : null;
  const files = useMemo(() => (root ? answer?.files ?? [] : []), [answer, root]);
  const { staged, unstaged } = useMemo(() => splitGitFiles(files), [files]);
  const viewed = files.find((file) => file.path === viewing) ?? null;
  const changedPaths = useMemo(() => new Set(files.map((file) => file.path)), [files]);

  const refresh = useCallback(async () => {
    setDiffVersion((value) => value + 1);
    await reload();
    announceGitTreeMoved();
  }, [reload]);

  /** The words a failed answer has: the tool's, or ours where the program itself is missing. */
  const failure = useCallback((result: { reason?: string; error?: string }) => {
    if (result.reason === 'git_missing') return t('git.gitMissing');
    if (result.reason === 'gh_missing') return t('git.ghMissing');
    return result.error || t('git.failed');
  }, [t]);

  /** One click: one command, its answer shown as it came, the status read again after. */
  const run = useCallback(
    async (action: Action, type: MessageType, payload: Record<string, unknown>): Promise<GitActionAnswer | null> => {
      if (!root || busy) return null;
      setBusy(action);
      setOutput(null);
      try {
        const result = await send<GitActionAnswer>(type, { workingDir: root, ...payload }, { timeout: ACTION_TIMEOUT });
        setOutput(result.status === 'error'
          ? { text: failure(result), failed: true }
          : result.output ? { text: result.output, failed: false } : null);
        await refresh();
        return result;
      } catch (reason) {
        setOutput({ text: reason instanceof Error ? reason.message : String(reason), failed: true });
        return null;
      } finally {
        setBusy(null);
      }
    },
    [busy, failure, refresh, root, send],
  );

  const writeMessage = useCallback(async () => {
    if (!root || busy) return;
    setBusy('message');
    setOutput(null);
    try {
      const result = await send<GitCommitMessageAnswer>(
        MessageType.WRITE_GIT_COMMIT_MESSAGE,
        { workingDir: root, ...(sessionId ? { sessionId } : {}) },
        { timeout: MESSAGE_TIMEOUT },
      );
      // A failed request leaves the box as it was.
      if (result.status === 'ok' && result.message) setMessage(result.message);
      else setOutput({ text: result.error || t('git.failed'), failed: true });
    } catch (reason) {
      setOutput({ text: reason instanceof Error ? reason.message : String(reason), failed: true });
    } finally {
      setBusy(null);
    }
  }, [busy, root, send, sessionId, t]);

  /** The chat's model reviews what is not committed yet; the answer replaces the last review. */
  const reviewChanges = useCallback(async () => {
    if (!root || busy) return;
    setBusy('review');
    setOutput(null);
    try {
      const result = await send<GitReviewAnswer>(
        MessageType.REVIEW_GIT_CHANGES,
        { workingDir: root, ...(sessionId ? { sessionId } : {}) },
        { timeout: REVIEW_TIMEOUT },
      );
      if (result.status === 'ok' && result.review) setReview(result.review);
      else setOutput({ text: failure(result), failed: true });
    } catch (reason) {
      setOutput({ text: reason instanceof Error ? reason.message : String(reason), failed: true });
    } finally {
      setBusy(null);
    }
  }, [busy, failure, root, send, sessionId]);

  const commit = useCallback(async () => {
    const result = await run('commit', MessageType.CREATE_GIT_COMMIT, { message });
    if (result?.status === 'ok') setMessage('');
  }, [message, run]);

  const createPullRequest = useCallback(async () => {
    setPrUrl(null);
    const result = await run('pr', MessageType.CREATE_GIT_PULL_REQUEST, { title: prTitle, body: prBody });
    if (result?.status === 'ok') {
      setPrOpen(false);
      setPrTitle('');
      setPrBody('');
      setPrUrl(result.url ?? null);
    }
  }, [prBody, prTitle, run]);

  const request = useChangesDockRequest();
  const [asked, setAsked] = useState<'commit' | 'review' | 'pullRequest' | null>(null);
  const messageBox = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (request?.view !== 'tree') return;
    if (request.folder) setPicked(request.folder);
    const action = takeChangesAction();
    if (action) setAsked(action);
  }, [request]);
  useEffect(() => {
    if (!asked || !open || !answer || busy) return;
    setAsked(null);
    if (!root) return;
    if (asked === 'commit') messageBox.current?.focus();
    else if (asked === 'pullRequest') setPrOpen(true);
    else void reviewChanges();
  }, [answer, asked, busy, open, reviewChanges, root]);

  const canCommit = staged.length > 0 && message.trim() !== '' && !busy;

  const summary = root && (
    <div className="flex min-w-0 shrink-0 items-center gap-2 text-caption text-text-secondary">
      <span dir="ltr" className="min-w-0 truncate font-mono text-text-primary" title={answer?.upstream ?? undefined}>
        {answer?.detached ? t('git.detached') : answer?.branch}
      </span>
      {answer?.upstream
        ? <span className="shrink-0">{t('git.aheadBehind', { ahead: answer.ahead ?? 0, behind: answer.behind ?? 0 })}</span>
        : !answer?.detached && <span className="shrink-0">{t('git.noUpstream')}</span>}
      <span className="ms-auto flex shrink-0 items-center gap-1.5">
        {tab === 'changes' && (
          <Button variant="line" size="sm" className="w-6 !px-0" aria-label={t('git.expand')} title={t('git.expand')} onClick={() => onExpand(viewing ?? undefined)}>
            <ArrowsPointingOutIcon className="h-3.5 w-3.5" aria-hidden />
          </Button>
        )}
        <Button variant="line" size="sm" className="w-6 !px-0" disabled={busy !== null} aria-label={t('git.refresh')} title={t('git.refresh')} onClick={() => void refresh()}>
          <ArrowPathIcon className="h-3.5 w-3.5" aria-hidden />
        </Button>
      </span>
    </div>
  );

  return (
    <div className={open ? 'contents' : 'hidden'}>
        <div className="git-panel-files flex shrink-0 flex-col gap-2 overflow-auto border-border-subtle p-2" aria-busy={loading || busy !== null}>
          {projects.length > 1 && (
            <label className="flex items-center gap-2 text-caption text-text-secondary">
              {t('git.repository')}
              <Select
                ariaLabel={t('git.repository')}
                value={folder ?? ''}
                onChange={setPicked}
                className="min-w-0 flex-1"
                options={projects.map((project) => ({ value: project.path, label: project.name, title: project.path }))}
              />
            </label>
          )}
          {summary}

          {!folder && <p className="m-0 text-label text-text-secondary">{t('git.noProject')}</p>}
          {folder && !answer && <p role="status" className="m-0 text-label text-text-secondary">{t('git.loading')}</p>}
          {answer?.status === 'error' && <pre role="alert" dir="auto" className="m-0 whitespace-pre-wrap text-label text-state-error-fg">{failure(answer)}</pre>}
          {answer?.status === 'ok' && answer.repository === false && (
            <pre dir="auto" className="m-0 whitespace-pre-wrap text-label text-text-secondary">{answer.message}</pre>
          )}

          {root && tab === 'history' && (
            <Suspense fallback={null}>
              <GitHistory root={root} version={diffVersion} selected={commitShown?.sha ?? null} onSelect={setCommitShown} />
            </Suspense>
          )}
          {root && tab === 'changes' && (
            <>
              <textarea
                ref={messageBox}
                rows={3}
                value={message}
                dir="auto"
                aria-label={t('git.messageLabel')}
                placeholder={t('git.messagePlaceholder')}
                onChange={(event) => setMessage(event.target.value)}
                className={`${fieldClass} shrink-0 resize-y`}
              />
              <div className="flex flex-wrap items-center gap-1.5">
                <Button variant="line" size="sm" disabled={busy !== null} title={t('git.writeMessageTitle')} onClick={() => void writeMessage()}>
                  {busy === 'message' ? t('git.writingMessage') : t('git.writeMessage')}
                </Button>
                <Button variant="primary" disabled={!canCommit} title={staged.length === 0 ? t('git.commitHint') : undefined} onClick={() => void commit()}>
                  {t('git.commit')}
                </Button>
                <Button variant="line" size="sm" disabled={busy !== null} onClick={() => void run('push', MessageType.PUSH_GIT_BRANCH, {})}>
                  {t('git.push')}
                </Button>
                <Button variant="line" size="sm" disabled={busy !== null} aria-expanded={prOpen} onClick={() => setPrOpen((value) => !value)}>
                  {t('git.createPr')}
                </Button>
                <Button variant="line" size="sm" disabled={busy !== null || files.length === 0} title={t('git.reviewHint')} onClick={() => void reviewChanges()}>
                  {busy === 'review' ? t('git.reviewing') : t('git.review')}
                </Button>
                <Button variant="line" size="sm" title={t('summary.explainHint')} onClick={() => openChangeExplanation(root)}>
                  {t('summary.explain')}
                </Button>
              </div>

              {prOpen && (
                <div className="flex shrink-0 flex-col gap-1.5 rounded-md border border-border-subtle p-2">
                  <input
                    value={prTitle}
                    dir="auto"
                    aria-label={t('git.prTitle')}
                    placeholder={t('git.prTitlePlaceholder')}
                    onChange={(event) => setPrTitle(event.target.value)}
                    className={fieldClass}
                  />
                  {prTitle.trim() !== '' && (
                    <textarea
                      rows={3}
                      value={prBody}
                      dir="auto"
                      aria-label={t('git.prBody')}
                      placeholder={t('git.prBody')}
                      onChange={(event) => setPrBody(event.target.value)}
                      className={`${fieldClass} resize-y`}
                    />
                  )}
                  <Button variant="line" size="sm" className="self-start" disabled={busy !== null} onClick={() => void createPullRequest()}>
                    {t('git.prCreate')}
                  </Button>
                </div>
              )}

              {busy && busy !== 'message' && busy !== 'review' && <p role="status" className="m-0 text-caption text-text-secondary">{t('git.running')}</p>}
              {busy === 'review' && <p role="status" className="m-0 text-caption text-text-secondary">{t('git.reviewRunning')}</p>}
              {output && (
                <pre
                  role={output.failed ? 'alert' : 'status'}
                  dir="auto"
                  className={`m-0 max-h-[160px] shrink-0 overflow-auto whitespace-pre-wrap text-caption ${output.failed ? 'text-state-error-fg' : 'text-text-secondary'}`}
                >
                  {output.text}
                </pre>
              )}
              {review && (
                <GitReviewResult
                  review={review}
                  files={changedPaths}
                  onOpen={setViewing}
                  onClose={() => setReview(null)}
                />
              )}
              {prUrl && (
                <button
                  type="button"
                  dir="ltr"
                  className="self-start truncate text-caption text-text-link underline"
                  onClick={() => { void getAdapter().openUrl(prUrl).catch(() => undefined); }}
                >
                  {prUrl}
                </button>
              )}

              <GitFileList
                title={t('git.staged')}
                files={staged}
                letter={(file) => file.index}
                viewing={viewing}
                disabled={busy !== null}
                onView={setViewing}
                allLabel={t('git.unstageAll')}
                onAll={() => void run('unstage', MessageType.UNSTAGE_GIT_FILES, { all: true })}
                rowLabel={(path) => t('git.unstage', { path })}
                rowIcon={<MinusIcon className="h-3.5 w-3.5" aria-hidden />}
                onRow={(path) => void run('unstage', MessageType.UNSTAGE_GIT_FILES, { paths: [path] })}
              />
              <GitFileList
                title={t('git.unstaged')}
                files={unstaged}
                letter={(file) => (file.kind === 'untracked' ? 'U' : file.kind === 'unmerged' ? '!' : file.worktree)}
                viewing={viewing}
                disabled={busy !== null}
                onView={setViewing}
                allLabel={t('git.stageAll')}
                onAll={() => void run('stage', MessageType.STAGE_GIT_FILES, { all: true })}
                rowLabel={(path) => t('git.stage', { path })}
                rowIcon={<PlusIcon className="h-3.5 w-3.5" aria-hidden />}
                onRow={(path) => void run('stage', MessageType.STAGE_GIT_FILES, { paths: [path] })}
              />
              {files.length === 0 && !loading && <p className="m-0 text-label text-text-secondary">{t('git.nothingChanged')}</p>}
            </>
          )}
        </div>
        <div className="min-h-0 min-w-0 flex-1 overflow-auto p-2">
          {tab === 'history' && root
            ? commitShown
              ? (
                <Suspense fallback={null}>
                  <GitCommitView root={root} commit={commitShown} />
                </Suspense>
              )
              : <p className="m-0 p-1 text-label text-text-secondary">{t('git.history.select')}</p>
            : root && viewed
            ? (
              <Suspense fallback={null}>
                <GitFileDiff root={root} file={viewed} version={diffVersion} />
              </Suspense>
            )
            : <p className="m-0 p-1 text-label text-text-secondary">{t('git.selectFile')}</p>}
        </div>
    </div>
  );
}

function GitFileList({
  title, files, letter, viewing, disabled, onView, allLabel, onAll, rowLabel, rowIcon, onRow,
}: {
  title: string;
  files: readonly GitFileStatus[];
  letter: (file: GitFileStatus) => string;
  viewing: string | null;
  disabled: boolean;
  onView: (path: string) => void;
  allLabel: string;
  onAll: () => void;
  rowLabel: (path: string) => string;
  rowIcon: React.ReactNode;
  onRow: (path: string) => void;
}) {
  if (files.length === 0) return null;
  return (
    <section className="flex shrink-0 flex-col" aria-label={title}>
      <div className="flex items-center gap-2 py-0.5">
        <h4 className="m-0 text-caption font-semibold text-text-secondary">{title}</h4>
        <span className="text-caption tabular-nums text-text-tertiary">{files.length}</span>
        <button type="button" disabled={disabled} onClick={onAll} className="ms-auto rounded px-1 text-caption text-text-link hover:bg-surface-hover disabled:opacity-50">
          {allLabel}
        </button>
      </div>
      <ul className="m-0 list-none p-0">
        {files.map((file) => (
          <li key={file.path} className={`group flex items-center rounded-sm hover:bg-surface-hover ${viewing === file.path ? 'bg-surface-hover' : ''}`}>
            <button
              type="button"
              aria-current={viewing === file.path ? 'true' : undefined}
              onClick={() => onView(file.path)}
              title={file.origPath ? `${file.origPath} → ${file.path}` : file.path}
              className="flex min-w-0 flex-1 items-center gap-1.5 px-1 py-0.5 text-start text-caption text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
            >
              <span className="w-3 shrink-0 text-center font-mono text-text-tertiary" aria-hidden>{letter(file)}</span>
              <span dir="ltr" className="truncate font-mono">{file.path}</span>
            </button>
            <button
              type="button"
              disabled={disabled}
              aria-label={rowLabel(file.path)}
              title={rowLabel(file.path)}
              onClick={() => onRow(file.path)}
              className="grid h-5 w-5 shrink-0 place-items-center rounded text-text-secondary hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50"
            >
              {rowIcon}
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
