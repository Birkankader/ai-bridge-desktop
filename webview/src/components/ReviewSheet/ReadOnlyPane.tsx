import { useMemo } from 'react';
import { useTranslation } from '@/i18n';
import type { SessionFileChange } from '@/pages/ChatPage/changes/sessionChanges';
import { DiffCards } from './DiffCards';
import { rebuildEdit, type EditRecord, type EditStatus, type RebuiltEdit } from './editRecords';
import { SheetHeader, SheetSubBar, useSheet, type SheetNav } from './SheetParts';
import './reviewSheet.css';

interface Props {
  file: SessionFileChange;
  /** The file's calls in conversation order; any whose messages are not loaded are absent. */
  records: readonly EditRecord[];
  nav?: SheetNav;
}

/**
 * The edits Claude already made to one file, read-only (session changes mode).
 *
 * Each call is a section: which one it is, what became of it, and its diff
 * rebuilt from the conversation (see rebuildEdit). Where the conversation does
 * not hold enough to draw a diff, the section says so; it never draws a guess.
 */
export function ReadOnlyPane({ file, records, nav }: Props) {
  const { t } = useTranslation('review');
  const { t: tw } = useTranslation('workspaces');
  const { close } = useSheet();
  // A review that reaches several projects says so in its heading (board 2E).
  const projectCount = nav?.groups?.filter((group) => group.project !== null).length ?? 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-testid="review-session-file">
      <SheetHeader
        kicker={projectCount > 1 ? tw('review.kickerProjects', { count: nav?.pills.length ?? 0, projects: projectCount }) : t('session.kicker')}
        filePath={file.path}
        added={file.added}
        removed={file.removed}
        nav={nav}
      />
      <SheetSubBar nav={nav} aside={<span className="text-text-secondary">{t('session.readOnly')}</span>} />

      <div className="flex min-h-0 flex-1 flex-col gap-[20px] overflow-auto bg-surface-base px-[20px] py-[14px]">
        {records.length === 0 && (
          <p className="m-0 py-[32px] text-center text-[14px] text-text-secondary">{t('session.notLoaded')}</p>
        )}
        {records.map((record, position) => (
          <EditSection key={record.toolUseId} record={record} number={position + 1} total={records.length} />
        ))}
      </div>

      <footer className="flex items-center justify-end border-t border-border-default bg-surface-raised px-[20px] py-[12px]">
        <button
          type="button"
          onClick={close}
          className="h-[38px] rounded-[9px] border border-border-default bg-surface-raised px-[16px] text-[14px] font-semibold text-text-primary hover:bg-surface-hover"
        >
          {t('sheet.close')}
        </button>
      </footer>
    </div>
  );
}

function EditSection({ record, number, total }: { record: EditRecord; number: number; total: number }) {
  const { t } = useTranslation('review');
  const rebuilt = useMemo(() => rebuildEdit(record), [record]);

  return (
    <section className="flex flex-col gap-[8px]" aria-label={t('session.edit', { number, total })} data-testid="review-session-edit">
      <div className="flex flex-wrap items-center gap-[8px] text-[13px]">
        <h3 className="m-0 text-[13px] font-semibold text-text-primary">{t('session.edit', { number, total })}</h3>
        <span className="font-mono text-[12px] text-text-secondary">{record.tool}</span>
        <StatusBadge status={record.status} />
      </div>
      <EditBody rebuilt={rebuilt} />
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
    <span className={`rounded-full px-[8px] py-px text-[11.5px] font-semibold ${STATUS_STYLE[status]}`}>
      {t(`session.status.${status}`)}
    </span>
  );
}

function EditBody({ rebuilt }: { rebuilt: RebuiltEdit }) {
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
          className="m-0 max-h-[384px] overflow-auto rounded-[10px] border border-border-default bg-surface-raised p-[12px] font-mono text-[12.5px] leading-5 text-text-primary"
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
      <DiffCards cards={rebuilt.cards} numbered={rebuilt.numbered} />
    </>
  );
}

function Notice({ children }: { children: string }) {
  return <p className="m-0 text-[12.5px] leading-[1.5] text-text-secondary">{children}</p>;
}
