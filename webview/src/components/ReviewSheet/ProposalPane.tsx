import { lazy, Suspense, useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from 'react';
import { PencilSquareIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import { BaseChangedBanner } from '@/pages/DiffPage/BaseChangedBanner';
import { useProposalReview } from '@/pages/DiffPage/useProposalReview';
import { buildDiffCards, diffOfTexts } from './diffRows';
import { DiffCards } from './DiffCards';
import { composeRejection, useLineNotes } from './lineNotes';
import { REVIEW_SHEET_COMMAND_EVENT, reviewShortcutLabel, type ReviewSheetCommand } from './reviewShortcuts';
import { SheetHeader, SheetSubBar, useSheet, type SheetNav } from './SheetParts';

/**
 * The editable renderer, loaded the first time someone chooses to edit. The
 * review itself is drawn by {@link DiffCards}; this is the heavier library the
 * old review used, kept for the one thing the cards do not do: typing into the
 * proposal (#305).
 */
const ReviewDiffSurface = lazy(() => import('@/pages/ChatPage/ReviewDiffSurface'));

interface Props {
  toolUseId: string;
  nav?: SheetNav;
  /** Whether this is the proposal on screen. The others stay mounted, hidden, so their picks and notes survive stepping. */
  active: boolean;
  /** An answer reached the CLI. The review of this proposal is over. */
  onResolved: () => void;
  /** Drawn instead of the "nothing left to review" message when the request holds no change to answer. */
  fallback?: ReactNode;
}

/**
 * One pending file edit in the sheet (board 2B): the diff as cards the reviewer
 * answers one by one, the file's notes for Claude, and the footer that settles
 * the request.
 *
 * It drives the same protocol as the review page: the picks become accepted
 * ranges, a typed correction becomes the edited text, "Allow all edits" installs
 * the session rule. "Reject and explain" is the chat prompt's own "No, and tell
 * Claude what to do differently": the explanation, with the line notes written
 * under it, goes as the reason of the declined tool call.
 */
export function ProposalPane({ toolUseId, nav, active, onResolved, fallback }: Props) {
  const { t } = useTranslation('review');
  const { t: tChat } = useTranslation('chat');
  const { registerEscape, close, titleId } = useSheet();
  const review = useProposalReview(toolUseId, onResolved);
  const { preview, decisions, edited, resolving, canPickHunks } = review;
  const notes = useLineNotes();

  const [editing, setEditing] = useState(false);
  const [explaining, setExplaining] = useState(false);
  const [explanation, setExplanation] = useState('');
  const [allowAll, setAllowAll] = useState(false);
  const explainField = useRef<HTMLTextAreaElement>(null);
  const explainId = useId();

  /*
   * The diff as cards, from the proposal as the reviewer has it now.
   *
   * Built from the edited text, not the untouched proposal, so what a typed
   * correction changed shows here too. Block numbers come from the same
   * traversal the decisions are numbered by.
   */
  const cards = useMemo(() => {
    if (!preview) return [];
    return buildDiffCards(diffOfTexts(review.fileName, preview.oldContent, edited.contents));
  }, [preview, review.fileName, edited.contents]);

  const totals = useMemo(
    () => ({
      added: cards.reduce((sum, card) => sum + card.added, 0),
      removed: cards.reduce((sum, card) => sum + card.removed, 0),
    }),
    [cards],
  );

  const noteCount = notes.notes.length;
  const nothingKept = canPickHunks && decisions.keptCount === 0;

  const accept = useCallback(() => {
    if (resolving || nothingKept) return;
    void review.resolve(true, allowAll);
  }, [review, resolving, nothingKept, allowAll]);

  const openExplain = useCallback(() => {
    setEditing(false);
    setExplaining(true);
  }, []);

  const sendRejection = useCallback(() => {
    if (resolving) return;
    void review.rejectWithReason(composeRejection(explanation, notes.notes, review.fileName));
  }, [review, resolving, explanation, notes.notes]);

  // Escape closes the smallest thing that is open: a note being written, the
  // explanation box, and only then the sheet.
  const composerOpen = notes.composer !== null;
  useEffect(() => {
    if (!active) return;
    return registerEscape(() => {
      if (composerOpen) {
        notes.closeComposer();
        return true;
      }
      if (explaining) {
        setExplaining(false);
        return true;
      }
      return false;
    });
  }, [active, registerEscape, composerOpen, explaining, notes]);

  // The keyboard asks for accept and reject through one event (see reviewShortcuts).
  useEffect(() => {
    if (!active || !preview) return;
    const onCommand = (event: Event) => {
      const command = (event as CustomEvent<ReviewSheetCommand>).detail;
      if (command === 'accept') accept();
      else if (command === 'reject') openExplain();
    };
    window.addEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
    return () => window.removeEventListener(REVIEW_SHEET_COMMAND_EVENT, onCommand);
  }, [active, preview, accept, openExplain]);

  useEffect(() => {
    if (explaining) explainField.current?.focus();
  }, [explaining]);

  if (review.loading) {
    return (
      <div hidden={!active} className={`${active ? 'flex' : 'hidden'} min-h-0 flex-1 flex-col`}>
        <h2 id={active ? titleId : undefined} className="sr-only">
          {t('sheet.label')}
        </h2>
        <div className="flex flex-1 items-center justify-center text-[1.0769rem] text-text-secondary">{t('sheet.loading')}</div>
      </div>
    );
  }

  if (!preview) {
    return (
      <div hidden={!active} className={`${active ? 'flex' : 'hidden'} min-h-0 flex-1 flex-col`}>
        {fallback ?? <Unavailable titleId={active ? titleId : undefined} onClose={close} />}
      </div>
    );
  }

  const done = decisions.total - decisions.openCount;

  return (
    <div hidden={!active} className={`${active ? 'flex' : 'hidden'} min-h-0 flex-1 flex-col`} data-testid="review-proposal">
      <SheetHeader
        titled={active}
        kicker={t('sheet.kickerProposal')}
        filePath={preview.filePath}
        added={totals.added}
        removed={totals.removed}
        nav={nav}
      />

      <SheetSubBar
        nav={nav}
        aside={
          canPickHunks ? (
            <span className="inline-flex items-center gap-[10px] text-text-secondary">
              {decisions.openCount > 0
                ? t('progress.open', { done, total: decisions.total })
                : t('progress.done', { total: decisions.total })}
              {decisions.total <= 12 && (
                <span className="inline-flex gap-[3px]" aria-hidden>
                  {Array.from({ length: decisions.total }, (_, i) => (
                    <span
                      key={i}
                      className={`h-[4px] w-[26px] rounded-sm ${decisions.decisionFor(i) !== undefined ? 'bg-accent-primary' : 'bg-border-default'}`}
                    />
                  ))}
                </span>
              )}
            </span>
          ) : undefined
        }
      />

      {review.baseChanged.change && (
        <BaseChangedBanner
          change={review.baseChanged.change}
          refreshing={review.baseChanged.refreshing}
          onRefresh={() => void review.baseChanged.refresh()}
        />
      )}

      <div className="min-h-0 flex-1 overflow-auto bg-surface-base px-[20px] py-[14px]">
        {editing ? (
          <div className="overflow-hidden rounded-[10px] border border-border-default bg-surface-raised">
            <Suspense fallback={<div className="p-[16px] text-[1.0769rem] text-text-secondary">{tChat('reviewDiff.loading')}</div>}>
              <ReviewDiffSurface
                // Remounted when the review is rebuilt against another base (#359).
                key={`${preview.filePath}:${review.baseKey}`}
                preview={preview}
                proposedContents={edited.contents}
                onEdit={edited.applyEdit}
                isHunkEdited={edited.isHunkEdited}
                onResetHunk={review.resetHunk}
                decisions={canPickHunks ? decisions : undefined}
              />
            </Suspense>
          </div>
        ) : cards.length > 0 ? (
          <DiffCards
            cards={cards}
            decisions={canPickHunks ? decisions : undefined}
            notes={notes}
            disabled={resolving}
            filePath={preview.filePath}
          />
        ) : (
          <p className="m-0 py-[32px] text-center text-[1.0769rem] text-text-secondary">{t('proposal.noChange')}</p>
        )}
      </div>

      {explaining && (
        <div className="flex flex-col gap-[8px] border-t border-border-default bg-surface-raised px-[20px] py-[12px]" data-testid="review-explain">
          <label htmlFor={explainId} className="text-[1rem] font-semibold text-text-primary">
            {t('explain.title')}
          </label>
          <textarea
            id={explainId}
            ref={explainField}
            rows={3}
            dir="auto"
            value={explanation}
            placeholder={t('explain.placeholder')}
            className="w-full resize-none rounded-lg border border-border-default bg-surface-base px-[12px] py-[8px] text-[1.0385rem] leading-[1.45] text-text-primary outline-none focus:border-border-focus focus:ring-2 focus:ring-accent-primary-subtle"
            onChange={(event) => setExplanation(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
                event.preventDefault();
                event.stopPropagation();
                sendRejection();
              }
            }}
          />
          <div className="flex items-center gap-[8px]">
            <span className="me-auto text-[0.9231rem] text-text-secondary">
              {noteCount > 0 ? t('explain.withNotes', { count: noteCount }) : t('explain.noNotes')}
            </span>
            <button
              type="button"
              className="h-[32px] rounded-lg px-[12px] text-[1rem] font-semibold text-text-secondary hover:bg-surface-hover"
              onClick={() => setExplaining(false)}
            >
              {t('explain.cancel')}
            </button>
            <button
              type="button"
              disabled={resolving}
              className="h-[32px] rounded-lg border border-border-default bg-surface-raised px-[12px] text-[1rem] font-semibold text-text-primary hover:bg-surface-hover disabled:opacity-50"
              onClick={sendRejection}
            >
              {t('explain.submit')}
            </button>
          </div>
        </div>
      )}

      <footer className="flex flex-wrap items-center gap-[12px] border-t border-border-default bg-surface-raised px-[20px] py-[12px]">
        <button
          type="button"
          aria-pressed={editing}
          className="inline-flex h-[38px] items-center gap-[8px] rounded-[9px] px-[10px] text-[1.0769rem] font-semibold text-text-primary hover:bg-surface-hover"
          onClick={() => setEditing((on) => !on)}
        >
          <PencilSquareIcon className="h-[16px] w-[16px]" aria-hidden />
          {editing ? t('footer.stopEditing') : t('footer.edit')}
        </button>
        <label className="inline-flex items-center gap-[8px] text-[1rem]">
          <input
            type="checkbox"
            checked={allowAll}
            disabled={resolving}
            onChange={(event) => setAllowAll(event.target.checked)}
            className="m-0 h-[16px] w-[16px] accent-[var(--accent-primary)]"
          />
          {t('footer.allowAll')}
        </label>
        <span className="flex-1" />
        <button
          type="button"
          disabled={resolving}
          aria-expanded={explaining}
          title={reviewShortcutLabel('reject')}
          className="h-[38px] rounded-[9px] border border-border-default bg-surface-raised px-[16px] text-[1.0769rem] font-semibold text-text-primary hover:bg-surface-hover disabled:opacity-50"
          onClick={openExplain}
        >
          {t('footer.reject')}
        </button>
        <button
          type="button"
          disabled={resolving || nothingKept}
          title={nothingKept ? t('footer.acceptNone') : undefined}
          className="inline-flex h-[38px] items-center gap-[10px] rounded-[9px] bg-accent-primary px-[16px] text-[1.0769rem] font-semibold text-accent-primary-fg hover:bg-accent-primary-hover disabled:opacity-50"
          onClick={accept}
        >
          {t('footer.accept')}
          <kbd className="rounded border border-current px-[6px] py-px font-mono text-[0.8462rem] font-normal opacity-80">
            {reviewShortcutLabel('accept')}
          </kbd>
        </button>
      </footer>
    </div>
  );
}

function Unavailable({ onClose, titleId }: { onClose: () => void; titleId?: string }) {
  const { t } = useTranslation('review');
  return (
    <div className="flex flex-1 items-center justify-center p-[32px]">
      <div className="flex max-w-md flex-col items-center gap-[16px] text-center">
        <h2 id={titleId} className="m-0 text-[1.2308rem] font-semibold text-text-primary">{t('unavailable.title')}</h2>
        <p className="m-0 text-[1.0769rem] text-text-secondary">{t('unavailable.description')}</p>
        <button
          type="button"
          onClick={onClose}
          className="h-[36px] rounded-lg border border-border-default bg-surface-raised px-[16px] text-[1.0769rem] font-semibold text-text-primary hover:bg-surface-hover"
        >
          {t('sheet.close')}
        </button>
      </div>
    </div>
  );
}
