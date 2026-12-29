import { lazy, Suspense, useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import {
  CodeBracketSquareIcon,
  CommandLineIcon,
  DocumentTextIcon,
  FolderIcon,
  GlobeAltIcon,
  RectangleGroupIcon,
  StopIcon,
  XMarkIcon,
} from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { announceGitTreeMoved } from '@/components/ReviewSheet/useGitStatus';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useTranslation } from '@/i18n';
import {
  isEngineEventEnvelope,
  MessageType,
  type BitbucketRepositoryAnswer,
  type CanvasDocument,
  type GitActionAnswer,
  type GitSummaryAnswer,
} from '@/shared';
import { ChangeStat, PartialChangesNote, useOpenChangedFile } from '../changes/changesActions';
import { showChangesInDock } from '../changes/changesDock';
import { summarizeSessionChanges, type SessionFileChange } from '../changes/sessionChanges';
import { basenameOf } from '../message-renderers/stepSummary';
import { NativeProcessOutput } from '../message-renderers/components/NativeProcessOutput';
import { openCanvasDocument } from '../panels/canvasStore';
import { focusPanelsButton, setPanelOpen } from '../panels/panelState';
import { setBoardOpen } from '../taskBoard/boardState';
import { useNativeProcesses } from '../useNativeProcesses';
import { openChangeExplanation } from './changeExplanation';
import { BranchIcon } from './BranchIcon';
import { isRepository, useGitSummary } from './gitSummary';
import { nextStep, withoutRemote } from './nextStep';
import { closeSummary, SUMMARY_WIDTH_PX, type SummaryPlace } from './summaryState';

const PullRequestDialog = lazy(() => import('@/pages/BoardPage/PullRequestDialog').then((module) => ({ default: module.PullRequestDialog })));

/** A push may wait on the network, a hook or a credential window. */
const PUSH_TIMEOUT = 610_000;
/** The documents named before the rest is a count: the Canvas tab lists them all. */
const MAX_DOCUMENTS = 4;
/** The files of the conversation named before the rest is a count: the Changes tab lists them all. */
const MAX_FILES = 5;
const NO_CHANGES: readonly SessionFileChange[] = [];

const NUMBER = new Intl.NumberFormat();
const ROW = 'flex w-full min-w-0 items-center gap-2 rounded-md px-1.5 py-1 text-start text-label text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';
const ROW_ICON = 'h-4 w-4 shrink-0 text-text-tertiary';

/** A folder the chat works in: the project's name and its path. */
export interface SummaryFolder {
  name: string;
  path: string;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-1 border-t border-border-subtle pt-2.5 first:border-t-0 first:pt-0">
      <h3 className="m-0 px-1.5 text-caption font-semibold text-text-tertiary">{title}</h3>
      {children}
    </section>
  );
}

function LineCounts({ summary }: { summary: GitSummaryAnswer }) {
  return (
    <span dir="ltr" className="shrink-0 tabular-nums">
      <span style={{ color: 'var(--diff-add-text)' }}>+{NUMBER.format(summary.added ?? 0)}{summary.partly ? '…' : ''}</span>{' '}
      <span style={{ color: 'var(--diff-delete-text)' }}>−{NUMBER.format(summary.removed ?? 0)}</span>
    </span>
  );
}

/** What is not committed in the chat's project, and the one step it waits for. */
function ChangesSection({ folder, summary }: { folder: string; summary: GitSummaryAnswer }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const [busy, setBusy] = useState<'push' | 'pullRequest' | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [dialog, setDialog] = useState(false);
  const files = summary.files ?? 0;
  const step = nextStep(summary);
  const beyond = summary.base?.ahead ?? 0;

  // What went wrong with a push says nothing any more once the branch or its commits changed.
  useEffect(() => { setProblem(null); }, [folder, summary.branch, summary.head]);

  const push = async () => {
    setBusy('push');
    setProblem(null);
    try {
      const answer = await send<GitActionAnswer>(MessageType.PUSH_GIT_BRANCH, { workingDir: summary.root }, { timeout: PUSH_TIMEOUT });
      if (answer.status === 'error') setProblem(answer.error || t('git.failed'));
      announceGitTreeMoved();
    } catch (reason) {
      setProblem(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setBusy(null);
    }
  };

  /** A clone of the user's Bitbucket has the app's own dialog; any other remote goes through `gh`. */
  const pullRequest = async () => {
    setBusy('pullRequest');
    const answer = await send<BitbucketRepositoryAnswer>(MessageType.GET_BITBUCKET_REPOSITORY, { workingDir: summary.root }).catch(() => null);
    setBusy(null);
    if (answer?.repository) setDialog(true);
    else showChangesInDock({ view: 'tree', folder, action: 'pullRequest' });
  };

  return (
    <Section title={t('changes.title')}>
      <button type="button" className={ROW} title={t('summary.openChanges')} onClick={() => showChangesInDock({ view: 'tree', folder })}>
        <span className="min-w-0 flex-1 truncate">{files > 0 ? t('summary.files', { count: files }) : t('summary.clean')}</span>
        {files > 0 && <LineCounts summary={summary} />}
      </button>
      {step?.kind === 'resolve' && (
        <p className="m-0 px-1.5 text-caption text-state-warning-fg">{t('summary.conflicts', { count: step.files })}</p>
      )}
      {(step || files > 0 || beyond > 0) && (
        <div className="flex flex-col gap-1.5 px-1.5 pt-0.5">
          {step?.kind === 'resolve' && (
            <Button variant="primary" onClick={() => showChangesInDock({ view: 'tree', folder })}>{t('summary.resolve')}</Button>
          )}
          {step?.kind === 'commit' && (
            <Button variant="primary" onClick={() => showChangesInDock({ view: 'tree', folder, action: 'commit' })}>{t('git.commit')}</Button>
          )}
          {step?.kind === 'push' && (
            <Button variant="primary" disabled={busy !== null} onClick={() => void push()}>
              {busy === 'push' ? t('summary.pushing') : t('summary.push', { count: step.commits })}
            </Button>
          )}
          {step?.kind === 'pullRequest' && (
            <Button variant="primary" disabled={busy !== null} onClick={() => void pullRequest()}>{t('git.createPr')}</Button>
          )}
          {(files > 0 || beyond > 0) && (
            <div className="flex gap-1.5">
              {files > 0 && (
                <Button size="sm" className="flex-1" title={t('git.reviewHint')} onClick={() => showChangesInDock({ view: 'tree', folder, action: 'review' })}>
                  {t('git.review')}
                </Button>
              )}
              <Button size="sm" className="flex-1" title={t('summary.explainHint')} onClick={() => openChangeExplanation(folder)}>
                {t('summary.explain')}
              </Button>
            </div>
          )}
        </div>
      )}
      {problem && <pre role="alert" dir="auto" className="m-0 max-h-[140px] overflow-auto whitespace-pre-wrap px-1.5 text-caption text-state-error-fg [overflow-wrap:anywhere]">{problem}</pre>}
      {dialog && (
        <Suspense fallback={null}>
          <PullRequestDialog workingDir={folder} issueKey={null} onClose={() => { setDialog(false); announceGitTreeMoved(); }} />
        </Suspense>
      )}
    </Section>
  );
}

/**
 * The files this conversation changed, in place of the bar above the composer: the ones waiting for
 * an answer first. Nothing is drawn before the first.
 */
function ConversationSection({ changes, partial, loadOlder }: { changes: readonly SessionFileChange[]; partial: boolean; loadOlder?: () => Promise<void> }) {
  const { t } = useTranslation('chat');
  const openFile = useOpenChangedFile();
  const total = useMemo(() => summarizeSessionChanges(changes), [changes]);
  const files = useMemo(() => {
    const kept = changes.filter((change) => change.status !== 'rejected');
    return [...kept.filter((change) => change.status === 'pending'), ...kept.filter((change) => change.status !== 'pending')];
  }, [changes]);
  return (
    <Section title={t('summary.conversation')}>
      <button type="button" className={ROW} title={t('changes.reviewLabel')} onClick={() => showChangesInDock()}>
        <span className="min-w-0 flex-1 truncate">{t('changes.summary', { count: total.files })}</span>
        {total.pending > 0 && (
          <span className="shrink-0 rounded-full bg-state-pending-bg px-1.5 text-caption font-semibold text-state-pending-fg">{t('changes.waiting', { count: total.pending })}</span>
        )}
        <ChangeStat added={total.added} removed={total.removed} />
      </button>
      {files.slice(0, MAX_FILES).map((change) => (
        <button
          key={change.path}
          type="button"
          className={`${ROW} ${change.status === 'pending' ? '!text-state-pending-fg' : '!text-text-secondary'}`}
          title={change.status === 'pending' ? `${change.path}\n${t('changes.pending')}` : change.path}
          onClick={() => openFile(change)}
        >
          <span dir="ltr" className="min-w-0 flex-1 truncate font-mono text-caption">{basenameOf(change.path)}</span>
          <ChangeStat added={change.added} removed={change.removed} />
        </button>
      ))}
      {files.length > MAX_FILES && (
        <button type="button" className={`${ROW} !text-text-secondary`} onClick={() => showChangesInDock()}>
          {t('summary.moreFiles', { count: files.length - MAX_FILES })}
        </button>
      )}
      {partial && <PartialChangesNote loadOlder={loadOlder} className="px-1.5 text-caption" />}
    </Section>
  );
}

/** Where the chat works: the folder, its branch, and how far that is from the one it left. */
function ProjectSection({ folder, summary, others }: { folder: SummaryFolder; summary: GitSummaryAnswer; others: readonly SummaryFolder[] }) {
  const { t } = useTranslation('chat');
  const base = summary.base;
  const away = base && (base.ahead > 0 || base.behind > 0)
    ? [
      base.ahead > 0 && t('summary.ahead', { count: base.ahead, base: withoutRemote(base.name) }),
      base.behind > 0 && t('summary.behind', { count: base.behind, base: withoutRemote(base.name) }),
    ].filter(Boolean).join(' · ')
    : null;
  return (
    <Section title={t('summary.project')}>
      <button type="button" className={ROW} title={folder.path} onClick={() => setPanelOpen('files', true)}>
        <FolderIcon aria-hidden className={ROW_ICON} />
        <span className="truncate">{folder.name}</span>
      </button>
      <button type="button" className={ROW} title={summary.upstream ?? undefined} onClick={() => showChangesInDock({ view: 'tree', folder: folder.path })}>
        <BranchIcon className={ROW_ICON} />
        <span dir="ltr" className="truncate font-mono text-caption">{summary.detached || !summary.branch ? t('git.detached') : summary.branch}</span>
      </button>
      {away && <p className="m-0 ps-[30px] pe-1.5 text-caption text-text-tertiary">{away}</p>}
      {others.map((other) => <OtherFolder key={other.path} folder={other} />)}
    </Section>
  );
}

/** Another folder of the environment: its name and how much is not committed in it. */
function OtherFolder({ folder }: { folder: SummaryFolder }) {
  const { t } = useTranslation('chat');
  const summary = useGitSummary(folder.path);
  if (!summary || !isRepository(summary)) return null;
  return (
    <button type="button" className={ROW} title={`${folder.path}\n${summary.branch ?? t('git.detached')}`} onClick={() => showChangesInDock({ view: 'tree', folder: folder.path })}>
      <FolderIcon aria-hidden className={ROW_ICON} />
      <span className="min-w-0 flex-1 truncate">{folder.name}</span>
      {(summary.files ?? 0) > 0 && <span className="text-caption"><LineCounts summary={summary} /></span>}
    </button>
  );
}

const DOCUMENT_ICON = { markdown: DocumentTextIcon, code: CodeBracketSquareIcon, html: GlobeAltIcon } as const;

/** The documents the agent wrote on this chat's canvas. Nothing is drawn before the first. */
function OutputsSection({ sessionId, workingDir }: { sessionId: string; workingDir: string }) {
  const { t } = useTranslation('chat');
  const { send, subscribe } = useBridgeContext();
  const [documents, setDocuments] = useState<readonly CanvasDocument[]>([]);
  const load = useCallback(() => {
    void send<{ documents?: CanvasDocument[] }>(MessageType.GET_CANVAS, { workingDir, sessionId })
      .then((answer) => setDocuments(answer?.documents ?? []))
      .catch(() => undefined);
  }, [send, sessionId, workingDir]);
  useEffect(() => {
    setDocuments([]);
    load();
    const offEngine = subscribe(MessageType.ENGINE_EVENT, (message) => {
      if (isEngineEventEnvelope(message.payload) && message.payload.sessionId === sessionId && message.payload.event.type === 'canvas_updated') load();
    });
    const offChanged = subscribe(MessageType.CANVAS_CHANGED, (message) => {
      if ((message.payload as { sessionId?: string } | undefined)?.sessionId === sessionId) load();
    });
    return () => { offEngine(); offChanged(); };
  }, [load, sessionId, subscribe]);

  if (documents.length === 0) return null;
  return (
    <Section title={t('summary.outputs')}>
      {documents.slice(0, MAX_DOCUMENTS).map((document) => {
        const Icon = DOCUMENT_ICON[document.kind] ?? DocumentTextIcon;
        return (
          <button key={document.id} type="button" className={ROW} title={document.title} onClick={() => openCanvasDocument(sessionId, document.id)}>
            <Icon aria-hidden className={ROW_ICON} />
            <span dir="auto" className="truncate">{document.title}</span>
          </button>
        );
      })}
      {documents.length > MAX_DOCUMENTS && (
        <button type="button" className={`${ROW} !text-text-secondary`} onClick={() => setPanelOpen('canvas', true)}>
          {t('summary.moreOutputs', { count: documents.length - MAX_DOCUMENTS })}
        </button>
      )}
    </Section>
  );
}

/** What works behind the chat: the commands the agent left running and the subtasks it handed out. */
function RunningSection({ sessionId }: { sessionId: string | null }) {
  const { t } = useTranslation('chat');
  const { running, stop } = useNativeProcesses();
  const tasks = useNativeTasks()?.runningCount ?? 0;
  const [shown, setShown] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  if (running.length === 0 && tasks === 0) return null;
  return (
    <Section title={t('summary.running')}>
      {tasks > 0 && (
        <button type="button" className={ROW} onClick={() => setBoardOpen(true, sessionId)}>
          <RectangleGroupIcon aria-hidden className={ROW_ICON} />
          <span className="truncate">{t('summary.tasks', { count: tasks })}</span>
        </button>
      )}
      {running.map((process) => (
        <div key={process.processId}>
          <div className="flex items-center">
            <button type="button" className={ROW} aria-expanded={shown === process.processId} title={process.command} onClick={() => setShown(shown === process.processId ? null : process.processId)}>
              <CommandLineIcon aria-hidden className={ROW_ICON} />
              <span dir="ltr" className="truncate font-mono text-caption">{process.command}</span>
            </button>
            <button
              type="button"
              className="app-icon-button shrink-0"
              title={t('processes.stop')}
              aria-label={t('summary.stopCommand', { command: process.command })}
              onClick={() => {
                setProblem(null);
                stop(process).catch((reason: unknown) => setProblem(reason instanceof Error ? reason.message : t('processes.stopFailed')));
              }}
            >
              <StopIcon aria-hidden className="h-4 w-4" />
            </button>
          </div>
          {shown === process.processId && (
            <div className="max-h-[240px] overflow-auto px-1.5 py-1 text-caption">
              <NativeProcessOutput sessionId={sessionId ?? undefined} processId={process.processId} />
            </div>
          )}
        </div>
      ))}
      {problem && <p role="alert" className="m-0 px-1.5 text-caption text-state-error-fg">{problem}</p>}
    </Section>
  );
}

/**
 * The summary beside the chat: what the project holds that is not committed or pushed yet and the
 * step it waits for, where the chat works, what the agent made and what still runs. It stands there
 * by itself in a Git project; a section with nothing to say is not drawn. What opens from it opens
 * in the side dock, which takes its place until it is closed.
 *
 * `top` is where it starts, under the chat's header; `folders` are the chat's project first and
 * then the other folders of its environment. `changes` are the files the conversation changed,
 * counted from the loaded messages only while `partial`.
 */
export function SummaryColumn({ place, top, folders, sessionId, native, changes = NO_CHANGES, partial = false, loadOlder }: {
  place: Exclude<SummaryPlace, null>;
  top: number;
  folders: readonly SummaryFolder[];
  sessionId: string | null;
  native: boolean;
  changes?: readonly SessionFileChange[];
  partial?: boolean;
  loadOlder?: () => Promise<void>;
}) {
  const { t } = useTranslation('chat');
  const [main, ...others] = folders;
  const summary = useGitSummary(main?.path ?? null);
  const known = useMemo(() => (isRepository(summary) ? summary : null), [summary]);
  const close = () => {
    closeSummary();
    focusPanelsButton();
  };

  // Over the chat it is a visit: Escape ends it, as it does for whatever else covers the chat.
  useEffect(() => {
    if (place !== 'over') return undefined;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) return;
      event.preventDefault();
      closeSummary();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [place]);

  if (!main) return null;
  return (
    <aside
      aria-label={t('summary.title')}
      data-chat-summary={place}
      className={`absolute bottom-0 flex flex-col gap-3 overflow-y-auto border-s border-border-subtle bg-surface-base px-2 pb-3 pt-2 text-text-primary [scrollbar-width:thin] ${place === 'over' ? 'z-40 shadow-lg' : 'scene-through z-20'}`}
      style={{ top, insetInlineEnd: 0, width: SUMMARY_WIDTH_PX, maxWidth: '100%' }}
    >
      {known
        ? (
          <>
            <ChangesSection folder={main.path} summary={known} />
            {changes.some((change) => change.status !== 'rejected') && <ConversationSection changes={changes} partial={partial} loadOlder={loadOlder} />}
            <ProjectSection folder={main} summary={known} others={others} />
          </>
        )
        : others.length > 0 && (
          <Section title={t('summary.project')}>{others.map((other) => <OtherFolder key={other.path} folder={other} />)}</Section>
        )}
      {native && sessionId && <OutputsSection sessionId={sessionId} workingDir={main.path} />}
      {native && <RunningSection sessionId={sessionId} />}
      <button type="button" className="app-icon-button absolute end-1.5 top-1 z-10" title={t('summary.close')} aria-label={t('summary.close')} onClick={close}>
        <XMarkIcon aria-hidden className="h-4 w-4" />
      </button>
    </aside>
  );
}
