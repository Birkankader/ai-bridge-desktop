import { useCallback, useEffect, useMemo, useState } from 'react';
import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { useTranslation } from '@/i18n';
import { computeTurnChanges } from '@/pages/ChatPage/changes/turnChanges';
import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { MessageType, type GitFileStatus, type NativeCheckpointsResponse } from '@/shared';
import { groupFilesByProject } from '@/workspaces/groupByProject';
import { useGitStates } from '@/workspaces/useGitStates';
import { collectEditRecords, type EditRecord } from './editRecords';
import { GitFileDiff } from './GitFileDiff';
import { ProposalPane } from './ProposalPane';
import { ReadOnlyPane } from './ReadOnlyPane';
import { REVIEW_SHEET_COMMAND_EVENT, type ReviewSheetCommand } from './reviewShortcuts';
import { splitPath, type SheetNav, type SheetPillGroup } from './SheetParts';
import { useGitStatus } from './useGitStatus';

/** Step through the files with the keyboard: the shortcut arrives as an event (see reviewShortcuts). */
export function useFileShortcuts(count: number, index: number, onSelect: (index: number) => void): void {
  useEffect(() => {
    const onCommand = (event: Event) => {
      const command = (event as CustomEvent<ReviewSheetCommand>).detail;
      if (command === 'next-file' && index < count - 1) onSelect(index + 1);
      else if (command === 'previous-file' && index > 0) onSelect(index - 1);
    };
    window.addEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
    return () => window.removeEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
  }, [count, index, onSelect]);
}

const noteClass = 'm-0 px-[20px] py-[12px] text-[0.9615rem] leading-[1.5] text-text-secondary';

/**
 * Edits already made: a file bar, and for the selected file its edits read-only. A pending file jumps
 * to its proposal. The whole conversation's files, or one turn's, which may not be reverted from here
 * ([revertable]): a revert answers for the file's whole history, not for one turn of it.
 */
export function SessionFiles({ files: changedFiles, focusPath, revertable = true, empty }: {
  files: readonly SessionFileChange[];
  focusPath?: string;
  revertable?: boolean;
  empty: string;
}) {
  const { t } = useTranslation('review');
  const messages = useChatStreamMessages();

  // Files that span several projects of a workspace are grouped by project (board
  // 2E): the main project first, each group headed by its tag, branch and changes.
  const chatWorkspace = useChatWorkspace();
  const projectGroups = useMemo(() => {
    if (!chatWorkspace) return null;
    const groups = groupFilesByProject([...changedFiles], chatWorkspace.projects);
    return groups.filter((group) => group.project !== null).length > 1 ? groups : null;
  }, [chatWorkspace, changedFiles]);
  const files = useMemo(() => (projectGroups ? projectGroups.flatMap((group) => group.files) : changedFiles), [projectGroups, changedFiles]);
  const git = useGitStates(
    useMemo(() => (projectGroups ? projectGroups.flatMap((group) => (group.project ? [group.project.path] : [])) : []), [projectGroups]),
    projectGroups !== null,
  );
  const pillGroups = useMemo<SheetPillGroup[] | undefined>(() => {
    if (!projectGroups) return undefined;
    let from = 0;
    return projectGroups.map((group) => {
      const entry: SheetPillGroup = {
        key: group.project?.path ?? '',
        project: group.project,
        from,
        count: group.files.length,
        git: group.project ? git.get(group.project.path) : undefined,
      };
      from += group.files.length;
      return entry;
    });
  }, [projectGroups, git]);

  const ids = useMemo(() => files.flatMap((file) => file.toolUseIds), [files]);
  const records = useMemo(() => collectEditRecords(messages, ids), [messages, ids]);

  // By path: the list keeps moving while the conversation runs beside it, and the file stays on screen.
  const [selectedPath, setSelectedPath] = useState(focusPath);
  const selected = Math.max(0, files.findIndex((file) => file.path === selectedPath));
  const select = useCallback((index: number) => setSelectedPath(files[index]?.path), [files]);
  // Answered from the sheet, whether or not the result has reached the conversation yet.
  const [answered, setAnswered] = useState<ReadonlySet<string>>(new Set());

  const recordsOf = useCallback(
    (file: SessionFileChange): EditRecord[] =>
      file.toolUseIds.map((id) => records.get(id)).filter((record): record is EditRecord => !!record),
    [records],
  );

  const pendingIdOf = useCallback(
    (file: SessionFileChange): string | undefined => {
      const live = recordsOf(file).find((record) => record.status === 'pending' && !answered.has(record.toolUseId));
      if (live) return live.toolUseId;
      // The file was listed as pending but its call is not loaded here: the backend decides if there is a request.
      if (recordsOf(file).length === 0 && file.status === 'pending') {
        return file.toolUseIds.find((id) => !answered.has(id));
      }
      return undefined;
    },
    [recordsOf, answered],
  );

  const nav = useMemo<SheetNav>(
    () => ({
      pills: files.map((file) => {
        const own = recordsOf(file);
        const waiting = pendingIdOf(file) !== undefined;
        const declined = own.length > 0 && own.every((r) => r.status === 'declined' || r.status === 'failed');
        return {
          key: file.path,
          label: splitPath(file.path).name,
          title: file.path,
          added: file.added,
          removed: file.removed,
          tag: waiting ? t('files.waiting') : declined ? t('files.declined') : undefined,
        };
      }),
      index: selected,
      onSelect: select,
      groups: pillGroups,
    }),
    [files, recordsOf, pendingIdOf, selected, select, t, pillGroups],
  );

  useFileShortcuts(files.length, selected, select);

  const file = files[selected];
  if (!file) return <p className={noteClass}>{empty}</p>;

  const pendingId = pendingIdOf(file);
  const readOnly = <ReadOnlyPane file={file} records={recordsOf(file)} nav={nav} revertable={revertable} />;

  return pendingId ? (
    <ProposalPane
      key={pendingId}
      toolUseId={pendingId}
      nav={nav}
      active
      onResolved={() => setAnswered((prev) => new Set(prev).add(pendingId))}
      fallback={readOnly}
    />
  ) : (
    readOnly
  );
}

/**
 * What one turn changed: pick it, and read its edits. The turns come from the conversation's own
 * record of each edit; the built-in agent's checkpoint row for the same run says how many files and
 * commands its ledger holds, so a turn whose edits are not all in the loaded messages says so.
 */
export function TurnReview() {
  const { t } = useTranslation('review');
  const messages = useChatStreamMessages();
  const sessionId = useSessionContextOrNull()?.currentSessionId ?? null;
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const turns = useMemo(
    () => computeTurnChanges(messages, { settled: true }).filter((turn) => turn.files.length > 0 || turn.commands.length > 0),
    [messages],
  );
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const turn = turns.find((candidate) => candidate.key === selectedKey) ?? turns[turns.length - 1];

  const native = turns.some((candidate) => candidate.runId);
  const [ledger, setLedger] = useState<NativeCheckpointsResponse | null>(null);
  useEffect(() => {
    if (!native || !sessionId || !workingDir) return;
    let live = true;
    void getBridgeClient()
      .request<NativeCheckpointsResponse>(MessageType.GET_NATIVE_CHECKPOINTS, { sessionId, workingDir })
      .then((response) => { if (live && Array.isArray(response?.checkpoints)) setLedger(response); })
      // The ledger only adds a sentence; the turns are read from the conversation.
      .catch(() => undefined);
    return () => { live = false; };
  }, [native, sessionId, workingDir]);
  const checkpoint = turn?.runId ? ledger?.checkpoints.find((row) => row.runId === turn.runId) : undefined;

  if (!turn) return <p className={noteClass}>{t('turns.empty')}</p>;

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="review-turns">
      <ol aria-label={t('turns.label')} className="m-0 max-h-[30%] shrink-0 list-none overflow-y-auto border-b border-border-subtle p-[6px]">
        {turns.map((candidate) => {
          const added = candidate.files.reduce((sum, file) => sum + file.added, 0);
          const removed = candidate.files.reduce((sum, file) => sum + file.removed, 0);
          const current = candidate.key === turn.key;
          return (
            <li key={candidate.key}>
              <button
                type="button"
                aria-current={current ? 'true' : undefined}
                onClick={() => setSelectedKey(candidate.key)}
                className={`flex h-[30px] w-full items-center gap-[10px] rounded-md px-[8px] text-start text-[0.9615rem] hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${current ? 'bg-accent-primary-subtle text-text-primary' : 'text-text-secondary'}`}
              >
                <span className="shrink-0 font-semibold">{t('turns.turn', { number: candidate.number })}</span>
                <span className="min-w-0 flex-1 truncate" dir="auto">{candidate.label.replace(/\s+/g, ' ').trim() || t('turns.noLabel')}</span>
                <span dir="ltr" className="inline-flex shrink-0 gap-[6px] font-mono text-[0.9231rem]">
                  <span style={{ color: 'var(--diff-add-text)' }}>+{added}</span>
                  <span style={{ color: 'var(--diff-delete-text)' }}>−{removed}</span>
                </span>
              </button>
            </li>
          );
        })}
      </ol>
      {turn.commands.length > 0 && <p className={noteClass}>{t('turns.commands', { count: turn.commands.length })}</p>}
      {checkpoint && checkpoint.fileCount > turn.files.length && <p className={noteClass}>{t('turns.ledger', { count: checkpoint.fileCount })}</p>}
      <SessionFiles key={turn.key} files={turn.files} revertable={false} empty={t('turns.noFiles')} />
    </div>
  );
}

/**
 * What `git diff` says of the working tree now: it also sees what commands changed, what the user
 * changed by hand and what was uncommitted before the chat began, none of which the conversation
 * records. Read when the view opens and when asked, with lines open to comments like any other diff.
 */
export function WorkingTreeReview({ focusPath }: { focusPath?: string }) {
  const { t } = useTranslation('review');
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const projects = useChatWorkspace()?.projects ?? [];
  const [picked, setPicked] = useState<string | null>(null);
  const folder = picked ?? workingDir;
  const { answer, loading, reload } = useGitStatus(folder, true);
  const [selectedPath, setSelectedPath] = useState(focusPath ?? null);
  const [version, setVersion] = useState(0);

  const root = answer?.status === 'ok' && answer.repository ? answer.root ?? null : null;
  const files = useMemo<readonly GitFileStatus[]>(() => (root ? answer?.files ?? [] : []), [answer, root]);
  const file = files.find((candidate) => candidate.path === selectedPath) ?? files[0];
  const index = file ? files.indexOf(file) : 0;
  const select = useCallback((next: number) => setSelectedPath(files[next]?.path ?? null), [files]);
  useFileShortcuts(files.length, index, select);

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="review-working-tree">
      <div className="flex shrink-0 flex-wrap items-center gap-[8px] border-b border-border-subtle px-[20px] py-[8px]">
        <span className="min-w-0 flex-1 text-[0.9615rem] text-text-secondary">{t('tree.basis')}</span>
        {projects.length > 1 && (
          <select
            value={folder ?? ''}
            aria-label={t('tree.project')}
            onChange={(event) => setPicked(event.target.value)}
            className="h-[28px] rounded border border-border-default bg-surface-raised px-1 text-[0.9615rem] text-text-primary"
          >
            {projects.map((project) => <option key={project.path} value={project.path}>{project.name}</option>)}
          </select>
        )}
        <button
          type="button"
          disabled={loading}
          onClick={() => { setVersion((value) => value + 1); void reload(); }}
          className="inline-flex min-h-[28px] items-center rounded px-2 text-[0.9615rem] underline underline-offset-2 hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50"
        >
          {t('tree.refresh')}
        </button>
      </div>
      {!answer && <p role="status" className={noteClass}>{t('tree.loading')}</p>}
      {answer?.status === 'error' && (
        <pre role="alert" dir="auto" className="m-0 whitespace-pre-wrap px-[20px] py-[12px] text-[0.9615rem] text-state-error-fg">
          {answer.reason === 'git_missing' ? t('tree.gitMissing') : answer.error}
        </pre>
      )}
      {answer?.status === 'ok' && answer.repository === false && (
        <pre dir="auto" className="m-0 whitespace-pre-wrap px-[20px] py-[12px] text-[0.9615rem] text-text-secondary">{answer.message}</pre>
      )}
      {root && files.length === 0 && <p className={noteClass}>{t('tree.empty')}</p>}
      {root && file && (
        <>
          <ul aria-label={t('tree.files')} className="m-0 max-h-[30%] shrink-0 list-none overflow-y-auto border-b border-border-subtle p-[6px]">
            {files.map((candidate) => (
              <li key={candidate.path}>
                <button
                  type="button"
                  aria-current={candidate === file ? 'true' : undefined}
                  onClick={() => setSelectedPath(candidate.path)}
                  className={`flex h-[28px] w-full items-center gap-[8px] rounded-md px-[8px] text-start font-mono text-[0.9231rem] hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus ${candidate === file ? 'bg-accent-primary-subtle text-text-primary' : 'text-text-secondary'}`}
                >
                  <span aria-hidden className="w-[14px] shrink-0 text-center">{candidate.kind === 'untracked' ? 'U' : candidate.worktree !== '.' ? candidate.worktree : candidate.index}</span>
                  <span dir="ltr" className="truncate" title={candidate.path}>{candidate.path}</span>
                </button>
              </li>
            ))}
          </ul>
          <div className="min-h-0 flex-1 overflow-auto bg-surface-base px-[20px] py-[14px]">
            <GitFileDiff root={root} file={file} version={version} />
          </div>
        </>
      )}
    </div>
  );
}
