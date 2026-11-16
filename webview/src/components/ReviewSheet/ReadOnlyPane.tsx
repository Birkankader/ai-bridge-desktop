import { useContext, useEffect, useMemo, useState } from 'react';
import { ArrowTopRightOnSquareIcon, Bars3BottomLeftIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { getAdapter } from '@/adapters';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { useSessionContextOrNull } from '@/contexts/SessionContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { MessageType, type NativeEditRevertPreview } from '@/shared';
import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';
import { MessageMarkdown } from '@/pages/ChatPage/performance/MessageMarkdown';
import { CommentableDiffCards } from './DiffCards';
import { closeReviewSheet } from './reviewSheetStore';
import { buildDiffCards, diffOfTexts } from './diffRows';
import { aggregateEditChain, rebuildEdit, type EditChain, type EditRecord, type EditStatus, type RebuiltEdit } from './editRecords';
import { DockIconButton, SheetContext, SheetHeader, SheetSubBar, type SheetNav } from './SheetParts';
import './reviewSheet.css';

interface Props {
  file: SessionFileChange;
  /** The file's calls in conversation order; any whose messages are not loaded are absent. */
  records: readonly EditRecord[];
  nav?: SheetNav;
  /** False where the pane shows part of a file's history (one turn): a revert answers for all of it. */
  revertable?: boolean;
}

const MARKDOWN_FILE = /\.(md|markdown|mdx|mdown)$/i;

/** Whether the final-document preview is meaningful for this file type. */
export function isMarkdownFile(filePath: string): boolean {
  return MARKDOWN_FILE.test(filePath.replace(/[?#].*$/, ''));
}

/**
 * The edits Claude already made to one file, read-only (session changes mode).
 *
 * Each call is a section: which one it is, what became of it, and its diff
 * rebuilt from the conversation (see rebuildEdit). When every call the file
 * records is loaded and is a complete, applied, continuous full-text edit, the
 * net before/after is drawn first as well; anything less keeps the per-edit
 * view and says why. Where the conversation does not hold enough to draw a
 * diff, the section says so; it never draws a guess.
 */
export function ReadOnlyPane({ file, records, nav, revertable = true }: Props) {
  const { t } = useTranslation('review');
  const { t: tw } = useTranslation('workspaces');
  // A review that reaches several projects says so in its heading (board 2E).
  const projectCount = nav?.groups?.filter((group) => group.project !== null).length ?? 0;
  const [wrap, setWrap] = useState(true);
  // The revert just written in this sheet, before the conversation's next projection arrives.
  const [revertedTo, setRevertedTo] = useState<string | null | undefined>(file.revertedTo);
  useEffect(() => { setRevertedTo(file.revertedTo); }, [file.revertedTo, file.path]);
  // The file's own call list, not just the loaded subset: a missing record must
  // never yield a total file change.
  const chain = useMemo(
    () => aggregateEditChain(records, file.toolUseIds, revertedTo),
    [records, file.toolUseIds, revertedTo],
  );
  const explainFallback = chain.kind === 'unavailable' && chain.reason !== 'none'
    && (records.length > 1 || file.toolUseIds.length > records.length);
  // One applied edit IS the net change: showing it twice said the same thing in
  // two headers with the same diff under each. Its identity stays as one line.
  const singleEdit = chain.kind === 'net' && records.length === 1 ? records[0] : null;
  const docked = useContext(SheetContext)?.docked ?? false;
  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="review-session-file">
      <SheetHeader
        kicker={projectCount > 1 ? tw('review.kickerProjects', { count: nav?.pills.length ?? 0, projects: projectCount }) : t('session.appliedChanges')}
        filePath={file.path}
        added={file.added}
        removed={file.removed}
        nav={nav}
        actions={docked && (
          <>
            <DockIconButton label={t('session.openFile')} onClick={() => { void getAdapter().openFile(file.path); }}>
              <ArrowTopRightOnSquareIcon className="h-[15px] w-[15px]" aria-hidden />
            </DockIconButton>
            <DockIconButton label={t('session.wrapLines')} pressed={wrap} onClick={() => setWrap((value) => !value)}>
              <Bars3BottomLeftIcon className="h-[15px] w-[15px]" aria-hidden />
            </DockIconButton>
          </>
        )}
      />
      {!docked && <SheetSubBar nav={nav} searchable aside={
        <span className="flex flex-wrap items-center justify-end gap-[8px] text-text-secondary">
          <button
            type="button"
            onClick={() => { void getAdapter().openFile(file.path); }}
            className="inline-flex min-h-[28px] items-center rounded px-2 text-body-sm underline underline-offset-2 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            {t('session.openFile')}
          </button>
          <button
            type="button"
            aria-pressed={wrap}
            onClick={() => setWrap((value) => !value)}
            className="inline-flex min-h-[28px] items-center rounded px-2 text-body-sm underline underline-offset-2 hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            {t('session.wrapLines')}
          </button>
          <span className="px-1">{t('session.readOnly')}</span>
        </span>
      } />}

      <div data-wrap={wrap ? 'on' : 'off'} className={`flex min-h-0 flex-1 flex-col overflow-auto bg-surface-base ${docked ? 'gap-[12px] px-[12px] py-[10px]' : 'gap-[20px] px-[20px] py-[14px]'}`}>
        {records.length === 0 && (
          <p className="m-0 py-[32px] text-center text-title text-text-secondary">{t('session.notLoaded')}</p>
        )}
        {chain.kind === 'net' && <NetChange chain={chain} filePath={file.path} />}
        {singleEdit && <EditIdentity record={singleEdit} />}
        {chain.kind === 'unavailable' && explainFallback && (
          <Notice>{t(`session.aggregate.${chain.reason}`)}</Notice>
        )}
        {revertable && <RevertSection file={file} records={records} onReverted={setRevertedTo} />}
        {records.length > 1 && chain.kind === 'net' && (
          <details data-testid="review-individual-edits" className="flex flex-col gap-[8px]">
            <summary className="inline-flex min-h-[28px] w-fit cursor-pointer items-center rounded px-2 text-body font-semibold text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus">
              {t('session.individualEdits')}
            </summary>
            <div className="flex flex-col gap-[20px] pt-[8px]">
              {records.map((record, position) => (
                <EditSection key={record.toolUseId} record={record} number={position + 1} total={records.length} filePath={file.path} />
              ))}
            </div>
          </details>
        )}
        {/* A heading never sits above nothing: with one edit there is no per-edit
            section to disclose, and with no provable net change the per-edit
            sections are the only view. */}
        {chain.kind !== 'net' && records.map((record, position) => (
          <EditSection key={record.toolUseId} record={record} number={position + 1} total={records.length} filePath={file.path} />
        ))}
      </div>
    </div>
  );
}

/**
 * Reverting a recorded native edit, from the sheet that shows it.
 *
 * Offered only for a file the built-in agent edited in this chat, and only while the current
 * bytes still match the edit's recorded result: the core answers with the reason otherwise and
 * nothing is offered. A file-level revert and per-hunk reverts both go through the checkpoint
 * ledger, so each one can be restored like any other native edit.
 */
function RevertSection({ file, records, onReverted }: {
  file: SessionFileChange;
  records: readonly EditRecord[];
  onReverted?: (afterText: string | null) => void;
}) {
  const { t } = useTranslation('review');
  const session = useSessionContextOrNull();
  const workingDirectory = useWorkingDirOrNull()?.workingDirectory ?? null;
  const [preview, setPreview] = useState<NativeEditRevertPreview | null>(null);
  const [confirm, setConfirm] = useState<'file' | number | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const native = records.some((record) => record.tool === 'edit_file' || record.tool === 'write_file');
  const sessionId = session?.currentSessionId ?? null;
  if (!native || !sessionId || !workingDirectory || file.toolUseIds.length === 0) return null;

  const previewRevert = async () => {
    setBusy(true); setError('');
    try {
      const result = await getBridgeClient().request<NativeEditRevertPreview>(MessageType.PREVIEW_NATIVE_EDIT_REVERT, {
        workingDir: workingDirectory, sessionId, path: file.path,
      });
      setPreview(result);
      setNotice('');
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };
  const run = async (hunks: number[]) => {
    if (!preview?.previewId) return;
    setBusy(true); setError('');
    try {
      const result = await getBridgeClient().request<{ status: string; afterText?: string | null }>(MessageType.REVERT_NATIVE_EDIT, {
        workingDir: workingDirectory, sessionId, previewId: preview.previewId, hunks,
      });
      if (result.status === 'reverted') onReverted?.(result.afterText ?? null);
      setNotice(result.status === 'unchanged' ? t('session.revertUnchanged') : t('session.revertDone'));
      setPreview(null);
      setConfirm(null);
    } catch (reason) { setError(String(reason)); }
    finally { setBusy(false); }
  };
  const ask = (target: 'file' | number) => setConfirm(target);
  const confirmTarget = confirm === 'file' ? t('session.revertWholeFile') : t('session.revertHunk', { number: typeof confirm === 'number' ? confirm + 1 : 1 });

  return (
    <section data-testid="review-revert" className="flex flex-col gap-[8px] border-t border-border-subtle pt-[12px]">
      <h3 className="m-0 text-body font-semibold text-text-primary">{t('session.revertTitle')}</h3>
      <p className="m-0 text-body-sm leading-[1.5] text-text-secondary">{t('session.revertBasis')}</p>
      {!preview && <button type="button" disabled={busy} onClick={() => { void previewRevert(); }} className="inline-flex min-h-[28px] w-fit items-center rounded border border-border-default px-2 text-body-sm hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50">
        {t('session.revertFile')}
      </button>}
      {preview && !preview.canRevert && <Notice>{preview.reason ?? t('session.revertRefused')}</Notice>}
      {preview?.canRevert && <>
        {confirm !== null
          ? <div className="flex flex-wrap items-center gap-[8px]">
              <span className="text-body-sm">{t('session.revertConfirm', { target: confirmTarget })}</span>
              <button type="button" disabled={busy} onClick={() => { void run(confirm === 'file' ? [] : [confirm]); }} className="inline-flex min-h-[28px] items-center rounded bg-state-error-bg px-2 text-body-sm text-state-error-fg hover:opacity-85 focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50">{t('session.revertYes')}</button>
              <button type="button" disabled={busy} onClick={() => setConfirm(null)} className="inline-flex min-h-[28px] items-center rounded px-2 text-body-sm hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus">{t('session.revertCancel')}</button>
            </div>
          : <>
              <button type="button" disabled={busy} onClick={() => ask('file')} className="inline-flex min-h-[28px] w-fit items-center rounded border border-border-default px-2 text-body-sm hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50">{t('session.revertWholeFile')}</button>
              <ul className="flex flex-col gap-[6px]">
                {preview.hunks.map((hunk, index) => (
                  <li key={index} className="flex flex-wrap items-center gap-[8px] rounded border border-border-subtle p-[8px]">
                    <span className="font-mono text-label text-text-secondary">{t('session.revertHunkLines', { before: hunk.beforeLines.length, after: hunk.afterLines.length })}</span>
                    <code className="min-w-0 flex-1 truncate font-mono text-label" dir="ltr">{(hunk.beforeLines[0] ?? hunk.afterLines[0] ?? '').replace(/[\r\n]+$/, '')}</code>
                    <button type="button" disabled={busy} onClick={() => ask(index)} className="inline-flex min-h-[28px] items-center rounded border border-border-default px-2 text-body-sm hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus disabled:opacity-50">{t('session.revertHunk', { number: index + 1 })}</button>
                  </li>
                ))}
              </ul>
            </>}
      </>}
      {notice && <p role="status" className="m-0 text-body-sm text-state-success-fg">{notice}</p>}
      {error && <p role="alert" className="m-0 text-body-sm text-state-error-fg">{error}</p>}
    </section>
  );
}

/**
 * The net change of a provably complete, continuous chain. The basis is stated * beside it: the full text each applied edit recorded, not Git and not today's
 * disk. The Markdown preview exists only when that full text exists and the
 * file is Markdown; source files are never rendered as Markdown.
 */
function NetChange({ chain, filePath }: { chain: Extract<EditChain, { kind: 'net' }>; filePath: string }) {
  const { t } = useTranslation('review');
  const [document, setDocument] = useState(false);
  const cards = useMemo(() => buildDiffCards(diffOfTexts('file', chain.before, chain.after)), [chain]);
  const markdown = isMarkdownFile(filePath);
  // The dock has no room for the heading: the net change is what it shows first anyway.
  const docked = useContext(SheetContext)?.docked ?? false;
  return (
    <section className="flex flex-col gap-[8px]" data-testid="review-net-change" aria-label={t('session.netChange')}>
      {!docked && (
        <div className="flex flex-wrap items-baseline gap-[8px]">
          <h3 className="m-0 text-body font-semibold text-text-primary">{t('session.netChange')}</h3>
          <span className="text-body-sm text-text-secondary">{t('session.netBasis')}</span>
        </div>
      )}
      {cards.length > 0
        ? <CommentableDiffCards cards={cards} filePath={filePath} numbered onCommentAdded={closeReviewSheet} />
        : <Notice>{t('session.noNetChange')}</Notice>}
      {markdown && (
        <div>
          <button
            type="button"
            aria-expanded={document}
            onClick={() => setDocument((value) => !value)}
            className="inline-flex min-h-[28px] items-center rounded px-2 text-body-sm text-text-link underline underline-offset-2 hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
          >
            {document ? t('session.hideDocument') : t('session.showDocument')}
          </button>
        </div>
      )}
      {markdown && document && (
        <div className="review-document max-h-[480px] overflow-auto rounded-[10px] border border-border-default bg-surface-raised p-[16px]">
          <MessageMarkdown content={chain.after} isStreaming={false} workingDirectory={null} />
        </div>
      )}
    </section>
  );
}

/** Which call made the net change above, when it is the only one: its tool and status, one line. */
function EditIdentity({ record }: { record: EditRecord }) {
  return (
    <p data-testid="review-single-edit" className="m-0 flex flex-wrap items-center gap-[8px] text-label text-text-secondary">
      <span className="font-mono">{record.tool}</span>
      <StatusBadge status={record.status} />
    </p>
  );
}

function EditSection({ record, number, total, filePath }: { record: EditRecord; number: number; total: number; filePath: string }) {
  const { t } = useTranslation('review');
  const rebuilt = useMemo(() => rebuildEdit(record), [record]);

  return (
    <section className="flex flex-col gap-[8px]" aria-label={t('session.edit', { number, total })} data-testid="review-session-edit">
      <div className="flex flex-wrap items-center gap-[8px] text-body">
        <h3 className="m-0 text-body font-semibold text-text-primary">{t('session.edit', { number, total })}</h3>
        <span className="font-mono text-label text-text-secondary">{record.tool}</span>
        <StatusBadge status={record.status} />
      </div>
      <EditBody rebuilt={rebuilt} filePath={filePath} />
    </section>
  );
}

const STATUS_STYLE: Record<EditStatus, string> = {
  applied: 'bg-state-success-bg text-state-success-fg',
  declined: 'bg-state-error-bg text-state-error-fg',
  failed: 'bg-state-error-bg text-state-error-fg',
  pending: 'bg-state-pending-bg text-state-pending-fg',
};

function StatusBadge({ status }: { status: EditStatus }) {
  const { t } = useTranslation('review');
  return (
    <span className={`rounded-full px-[8px] py-px text-caption font-semibold ${STATUS_STYLE[status]}`}>
      {t(`session.status.${status}`)}
    </span>
  );
}

function EditBody({ rebuilt, filePath }: { rebuilt: RebuiltEdit; filePath: string }) {
  const { t } = useTranslation('review');

  if (rebuilt.kind === 'unavailable') {
    return <Notice>{t('session.unavailable')}</Notice>;
  }

  if (rebuilt.kind === 'plain') {
    return (
      <>
        <Notice>{rebuilt.reason === 'notebook-cell' ? t('session.notebookCell') : t('session.writeUnknownPrevious')}</Notice>
        <pre
          dir="ltr"
          className="m-0 max-h-[384px] overflow-auto rounded-[10px] border border-border-default bg-surface-raised p-[12px] font-mono text-body-sm leading-5 text-text-primary"
        >
          {rebuilt.lines.join('\n')}
        </pre>
      </>
    );
  }

  return (
    <>
      {rebuilt.newFile && <Notice>{t('session.newFile')}</Notice>}
      {!rebuilt.numbered && <Notice>{t('session.noLineNumbers')}</Notice>}
      <CommentableDiffCards cards={rebuilt.cards} filePath={filePath} numbered={rebuilt.numbered} onCommentAdded={closeReviewSheet} />
    </>
  );
}

function Notice({ children }: { children: string }) {
  return (
    <p className="m-0 text-body-sm leading-[1.5] text-text-secondary">{children}</p>
  );
}
