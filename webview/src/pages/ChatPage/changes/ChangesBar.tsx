import { useCallback, useEffect, useId, useMemo, useState } from 'react';
import toast from 'react-hot-toast';
import { ChevronDownIcon, DocumentPlusIcon } from '@heroicons/react/20/solid';
import { useReviewSheet } from '@/components/ReviewSheet';
import { syncSessionChanges } from '@/components/ReviewSheet/reviewSheetStore';
import { useGitStatus, useGitTreeMoved } from '@/components/ReviewSheet/useGitStatus';
import { useTranslation } from '@/i18n';
import { cn } from '@/utils/cn';
import { basenameOf, directoryOf } from '../message-renderers/stepSummary';
import { showChangesInDock } from './changesDock';
import { summarizeSessionChanges, type SessionFileChange } from './sessionChanges';
import { filesBeyondConversation } from './workingTreeChanges';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useChatWorkspace } from '@/contexts/WorkspacesContext';
import { ProjectTag } from '@/components/Workspaces/ProjectTag';
import { groupFilesByProject, projectOfFile } from '@/workspaces/groupByProject';

interface Props {
  changes: readonly SessionFileChange[];
  /**
   * True once a turn that ran a command is over: its effects are in no tool call, so the bar asks
   * `git status` what else differs. The read cannot start a repository's programs (`handlers/git.rs`).
   */
  askGit?: boolean;
  /**
   * True while older pages of the chat are not loaded: `changes` is worked out from the loaded
   * messages only, so the bar says so and offers to load the rest.
   */
  partial?: boolean;
  /** Loads every older page, after which `changes` covers the whole conversation. */
  loadOlder?: () => Promise<void>;
}

/** The note under the bar's first row while older pages are out, with the button that brings them. */
function PartialRow({ loadOlder }: { loadOlder?: () => Promise<void> }) {
  const { t } = useTranslation('chat');
  const [loading, setLoading] = useState(false);
  const load = async () => {
    if (!loadOlder || loading) return;
    setLoading(true);
    try {
      await loadOlder();
    } catch (error) {
      toast.error(t('changes.loadOlderFailed', { error: error instanceof Error ? error.message : String(error) }));
    } finally {
      setLoading(false);
    }
  };
  return (
    <div data-changes-partial className="flex min-h-[28px] items-center gap-[10px] border-t border-border-subtle px-[12px] py-[4px] text-body-sm text-text-secondary">
      <span className="min-w-0 flex-1">{t('changes.partial')}</span>
      {loadOlder && (
        <button
          type="button"
          onClick={() => void load()}
          disabled={loading}
          className="shrink-0 rounded-md px-[6px] text-text-link hover:bg-surface-hover disabled:text-text-tertiary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {loading ? t('changes.loadingOlder') : t('changes.loadOlder')}
        </button>
      )}
    </div>
  );
}

function Stat({ added, removed, label }: { added: number; removed: number; label: string }) {
  return (
    <span dir="ltr" role="img" aria-label={label} className="inline-flex shrink-0 gap-[6px] font-mono text-label">
      <span aria-hidden="true" className="text-state-success-fg">{`+${added}`}</span>
      <span aria-hidden="true" className="text-state-error-fg">{`−${removed}`}</span>
    </span>
  );
}

/**
 * The slim bar above the composer (board 2A): how many files this conversation
 * has changed and by how many lines, with "Review" to open the Changes tab of
 * the side dock, where they stay beside the chat as it runs.
 *
 * The count reads as a button too: it unfolds the list of files, and a click on
 * one opens the tab on that file. A file still waiting for an answer opens its
 * proposal in the review sheet instead, where it can be accepted or rejected.
 *
 * Under it, when a command ran, what else the working tree says differs: those files were never a
 * tool call, so only git knows them.
 *
 * In a long chat whose older pages are not loaded, the count covers the loaded messages only, so a
 * row says so and loads the rest, as the export does; it never passes a part off as the whole.
 *
 * Draws nothing until the agent has changed (or proposed to change) a file, or git lists one.
 */
export function ChangesBar({ changes, askGit = false, partial = false, loadOlder }: Props) {
  const { t } = useTranslation('chat');
  const { t: tw } = useTranslation('workspaces');
  const sheet = useReviewSheet();
  const listId = useId();
  const [open, setOpen] = useState(false);
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;

  const summary = useMemo(() => summarizeSessionChanges(changes), [changes]);
  const files = useMemo(() => changes.filter(change => change.status !== 'rejected'), [changes]);

  // In a workspace the bar says how many projects the changes reach.
  const chatWorkspace = useChatWorkspace();
  const touched = useMemo(
    () => (chatWorkspace
      ? groupFilesByProject(files, chatWorkspace.projects).flatMap(group => (group.project ? [group.project] : []))
      : []),
    [chatWorkspace, files],
  );
  const acrossProjects = touched.length > 1;

  // A review open beside the chat keeps up with it: the list moves, the view and the file stay.
  useEffect(() => {
    syncSessionChanges([...changes]);
  }, [changes]);

  const { answer, reload } = useGitStatus(workingDirectory, false);
  // Read when the turn is over, and again when an edit lands, which moves the tree too.
  useEffect(() => {
    if (askGit) void reload();
  }, [askGit, changes, reload]);
  // A commit from the Git panel takes a file off this row.
  useGitTreeMoved(useCallback(() => {
    if (askGit) void reload();
  }, [askGit, reload]));
  const root = askGit && answer?.status === 'ok' && answer.repository ? answer.root ?? null : null;
  const beyond = useMemo(
    () => (root ? filesBeyondConversation(answer?.files ?? [], root, changes, workingDirectory) : []),
    [answer, changes, root, workingDirectory],
  );

  if (summary.files === 0 && beyond.length === 0) return null;

  const workingTreeRow = beyond.length > 0 && (
    <button
      type="button"
      data-changes-working-tree
      title={beyond.map((file) => file.path).join('\n')}
      onClick={() => showChangesInDock({ view: 'tree' })}
      className="flex h-[28px] w-full items-center gap-[10px] border-t border-border-subtle px-[12px] text-start text-body-sm text-text-secondary first:border-t-0 hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
    >
      <span className="truncate">{t('git.beyondConversation', { count: beyond.length })}</span>
      <span className="ms-auto shrink-0 text-text-link">{t('git.beyondOpen')}</span>
    </button>
  );

  if (summary.files === 0) {
    return (
      <div data-changes-bar className="mb-[8px] overflow-hidden rounded-[9px] border border-border-default bg-surface-raised text-body">
        {workingTreeRow}
        {partial && <PartialRow loadOlder={loadOlder} />}
      </div>
    );
  }

  const openFile = (change: SessionFileChange) => {
    if (change.status === 'pending') {
      // The newest call for the file is the one still waiting.
      const waiting = change.toolUseIds[change.toolUseIds.length - 1];
      if (waiting) sheet.openProposal(waiting);
      return;
    }
    showChangesInDock({ focusPath: change.path });
  };

  return (
    <div data-changes-bar className="mb-[8px] overflow-hidden rounded-[9px] border border-border-default bg-surface-raised text-body">
      <div className="flex h-[34px] items-center gap-[10px] ps-[6px] pe-[6px]">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          onClick={() => setOpen(value => !value)}
          className="flex h-[28px] min-w-0 flex-1 items-center gap-[10px] rounded-md ps-[6px] pe-[4px] text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          <DocumentPlusIcon className="h-[16px] w-[16px] shrink-0 text-text-secondary" aria-hidden="true" />
          <span className="truncate">
            {acrossProjects
              ? tw('changes.summaryProjects', { count: summary.files, projects: touched.length })
              : t('changes.summary', { count: summary.files })}
          </span>
          {acrossProjects && touched.map(project => (
            <ProjectTag key={project.path} name={project.name} colorIndex={project.colorIndex} title={project.path} />
          ))}
          <Stat
            added={summary.added}
            removed={summary.removed}
            label={t('changes.statLabel', { added: summary.added, removed: summary.removed })}
          />
          {summary.pending > 0 && (
            <span className="shrink-0 rounded-full bg-state-pending-bg px-[8px] py-px text-label font-semibold text-state-pending-fg">
              {t('changes.waiting', { count: summary.pending })}
            </span>
          )}
          <ChevronDownIcon
            className={cn('ms-auto h-[14px] w-[14px] shrink-0 text-text-tertiary transition-transform', open && 'rotate-180')}
            aria-hidden="true"
          />
        </button>
        <button
          type="button"
          onClick={() => showChangesInDock()}
          aria-label={t('changes.reviewLabel')}
          className="h-[26px] shrink-0 rounded-[7px] bg-accent-primary-subtle px-[12px] text-body-sm font-semibold text-text-link transition-colors hover:bg-surface-pressed focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
        >
          {t('changes.review')}
        </button>
      </div>
      {partial && <PartialRow loadOlder={loadOlder} />}
      {open && (
        <ul id={listId} className="m-0 max-h-[160px] list-none overflow-y-auto border-t border-border-subtle p-0">
          {files.map(change => {
            const owner = acrossProjects && chatWorkspace ? projectOfFile(change.path, chatWorkspace.projects) : null;
            return (
            <li key={change.path}>
              <button
                type="button"
                onClick={() => openFile(change)}
                className="flex h-[32px] w-full items-center gap-[10px] px-[12px] text-start hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
              >
                {owner && <ProjectTag name={owner.name} colorIndex={owner.colorIndex} title={owner.path} />}
                <span dir="ltr" className="min-w-0 truncate">
                  <b className="font-mono text-body-sm font-semibold">{basenameOf(change.path)}</b>
                  <span className="ms-[8px] text-body-sm text-text-secondary">{directoryOf(change.path, owner?.path ?? workingDirectory)}</span>
                </span>
                <span className="ms-auto flex shrink-0 items-center gap-[10px]">
                  {change.status === 'pending' && (
                    <span className="text-label font-semibold text-state-pending-fg">{t('changes.pending')}</span>
                  )}
                  <Stat
                    added={change.added}
                    removed={change.removed}
                    label={t('changes.statLabel', { added: change.added, removed: change.removed })}
                  />
                </span>
              </button>
            </li>
            );
          })}
        </ul>
      )}
      {workingTreeRow}
    </div>
  );
}
