import { useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { ChatBubbleLeftIcon, CheckIcon, PlusIcon } from '@heroicons/react/20/solid';
import { useTranslation } from '@/i18n';
import type { HunkDecision } from '@/pages/DiffPage/useHunkDecisions';
import { tokenStyle, useRowTokens, type DiffToken } from './diffHighlight';
import type { DiffCard, DiffRow } from './diffRows';
import { inlineChangesOf, markPieces, type TextRange } from './inlineChanges';
import { noteKey, useLineComments, type LineNote, type LineNotes } from './lineNotes';
import './reviewSheet.css';
import { Button } from '@/components/Button';

/** How the reviewer's answer for a card is read and changed. */
export interface CardDecisions {
  decisionFor(index: number): HunkDecision | undefined;
  keep(index: number): void;
  undo(index: number): void;
  reset(index: number): void;
}

interface Props {
  cards: readonly DiffCard[];
  /** Absent for a read-only diff: no per-card controls. */
  decisions?: CardDecisions;
  /** Absent where notes make no sense (an edit already made). */
  notes?: LineNotes;
  /** An answer is on its way; the controls that change one are off. */
  disabled?: boolean;
  /** Whether the line numbers mean positions in the file. False for a diff of two snippets, which names no line. */
  numbered?: boolean;
  /** The file the cards are from: its name picks the syntax colour. Absent draws the lines as plain text. */
  filePath?: string;
}

/** Rows drawn per card before the rest wait behind a button; a rewritten file can run to thousands. */
const ROW_LIMIT = 300;

/**
 * The change as cards, one per block the reviewer decides on (board 2B).
 *
 * Each card has a header — where it is, how much it changes, the reviewer's
 * answer — and its lines in DM Mono: the file as it is on disk and as it would
 * be, side by side in two number columns, removed lines and added lines tinted.
 *
 * The arrow keys move between lines of a card and Enter writes a note on the
 * one selected, so notes do not depend on a pointer.
 */
export function DiffCards({ cards, decisions, notes, disabled = false, numbered = true, filePath }: Props) {
  return (
    <div className="flex flex-col gap-3">
      {cards.map((card, position) => (
        <DiffCardView
          key={card.block.index}
          card={card}
          number={position + 1}
          decision={decisions?.decisionFor(card.block.index)}
          decisions={decisions}
          notes={notes}
          disabled={disabled}
          numbered={numbered}
          filePath={filePath}
        />
      ))}
    </div>
  );
}

/**
 * A change already made, each of its lines open to a comment that goes into the chat composer as
 * context. The one way these cards are drawn wherever a diff is read rather than decided.
 */
export function CommentableDiffCards({ cards, filePath, numbered = true, onCommentAdded }: { cards: readonly DiffCard[]; filePath: string; numbered?: boolean; onCommentAdded?: () => void }) {
  const notes = useLineComments(filePath, onCommentAdded);
  return <DiffCards cards={cards} notes={notes} numbered={numbered} filePath={filePath} />;
}

interface CardProps {
  card: DiffCard;
  number: number;
  decision: HunkDecision | undefined;
  decisions?: CardDecisions;
  notes?: LineNotes;
  disabled: boolean;
  numbered: boolean;
  filePath?: string;
}

function DiffCardView({ card, number, decision, decisions, notes, disabled, numbered, filePath }: CardProps) {
  const { t } = useTranslation('review');
  const id = useId();
  const [limit, setLimit] = useState(ROW_LIMIT);
  const [active, setActive] = useState<number | null>(null);
  const linesRef = useRef<HTMLDivElement>(null);
  const tokens = useRowTokens(card, filePath);
  // A line edited in place, rather than removed or added whole, has the words that changed marked.
  const inline = useMemo(() => inlineChangesOf(card.rows), [card.rows]);

  const rows = card.rows.slice(0, limit);
  const hidden = card.rows.length - rows.length;
  const index = card.block.index;
  const cardNotes = notes ? notes.notes.filter((n) => card.rows.some((r) => anchorOf(r)?.key === noteKey(n.side, n.line))) : [];
  const toComposer = notes?.toComposer === true;
  // A comment can go on a line of a snippet too, which has no number: it is named by its text, and
  // this stand-in, below every real line, only says which row the box is open under.
  const anchorAt = (row: DiffRow, position: number) =>
    anchorOf(row) ?? (toComposer ? unnumberedAnchor(row, index, position) : null);

  const openNoteFor = useCallback(
    (row: DiffRow, position: number) => {
      const anchor = anchorOf(row) ?? (notes?.toComposer ? unnumberedAnchor(row, index, position) : null);
      if (!notes || !anchor) return;
      notes.openComposer({ side: anchor.side, line: anchor.line, excerpt: row.text });
    },
    [notes, index],
  );

  const onKeyDown = (event: React.KeyboardEvent) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setActive((current) => {
        const last = rows.length - 1;
        if (current === null) return event.key === 'ArrowDown' ? 0 : last;
        return Math.max(0, Math.min(last, current + (event.key === 'ArrowDown' ? 1 : -1)));
      });
    } else if (event.key === 'Enter' && active !== null && notes) {
      event.preventDefault();
      openNoteFor(rows[active], active);
    }
  };

  // Keep the selected line in view while the arrow keys move it.
  useEffect(() => {
    if (active === null) return;
    document.getElementById(`${id}-row-${active}`)?.scrollIntoView?.({ block: 'nearest' });
  }, [active, id]);

  const where = card.lineIsRemoved ? t('hunk.lineRemoved', { line: card.line }) : t('hunk.line', { line: card.line });

  return (
    <section
      className="review-hunk"
      data-decision={decision ?? 'open'}
      data-testid="review-hunk"
      aria-label={numbered ? t('hunk.label', { number, line: card.line }) : t('hunk.labelNoLine', { number })}
    >
      <div className="review-hunk-head">
        <span className="tabular-nums text-text-secondary text-body-sm" dir="auto">
          {numbered ? where : t('hunk.labelNoLine', { number })}
        </span>
        <span dir="ltr" className="inline-flex gap-1.5 font-mono text-body-sm" aria-label={t('stat.label', { added: card.added, removed: card.removed })}>
          <span style={{ color: 'var(--diff-add-text)' }}>+{card.added}</span>
          <span style={{ color: 'var(--diff-delete-text)' }}>−{card.removed}</span>
        </span>
        {cardNotes.length > 0 && (
          <span className="inline-flex items-center gap-1 text-body-sm font-semibold text-accent-primary">
            <ChatBubbleLeftIcon className="h-3.5 w-3.5" aria-hidden />
            {t('hunk.notes', { count: cardNotes.length })}
          </span>
        )}
        <span className="flex-1" />
        {toComposer && rows.length > 0 && <button type="button"
          className="rounded-md px-2 py-1 text-body-sm font-medium text-text-link hover:bg-surface-hover focus-visible:outline focus-visible:outline-border-focus"
          onClick={() => {
            const firstAdded = rows.findIndex(row => row.kind === 'add');
            const firstChange = firstAdded >= 0 ? firstAdded : rows.findIndex(row => row.kind === 'del');
            const position = active ?? Math.max(0, firstChange);
            openNoteFor(rows[position], position);
          }}>{t('comment.start')}</button>}
        {decisions && (
          <HunkAnswer
            number={number}
            decision={decision}
            disabled={disabled}
            onKeep={() => decisions.keep(index)}
            onUndo={() => decisions.undo(index)}
            onReset={() => decisions.reset(index)}
          />
        )}
      </div>

      {notes && (
        <span id={`${id}-hint`} className="sr-only">
          {toComposer ? t('comment.hint') : t('lines.hint')}
        </span>
      )}
      <div
        ref={linesRef}
        className="review-lines"
        role="listbox"
        tabIndex={0}
        aria-label={t('lines.label', { number })}
        aria-describedby={notes ? `${id}-hint` : undefined}
        aria-activedescendant={active !== null ? `${id}-row-${active}` : undefined}
        onKeyDown={onKeyDown}
        onBlur={() => setActive(null)}
      >
        {rows.map((row, position) => {
          const anchor = anchorAt(row, position);
          const note = notes && anchor ? notes.noteAt(anchor.side, anchor.line) : undefined;
          const composing = notes?.composer && anchor && notes.composer.side === anchor.side && notes.composer.line === anchor.line;
          const label = !anchor ? '' : toComposer ? commentLabel(t, anchor.line) : t('note.add', { line: anchor.line });
          return (
            <div key={position}>
              <div
                id={`${id}-row-${position}`}
                role="option"
                aria-selected={active === position}
                aria-label={rowLabel(t, row)}
                className={`review-ln ${row.kind === 'context' ? '' : row.kind}`}
                onClick={() => {
                  linesRef.current?.focus({ preventScroll: true });
                  setActive(position);
                }}
              >
                <span className="n">{row.oldNo ?? ''}</span>
                <span className="n">{row.newNo ?? ''}</span>
                <span className="sg" aria-hidden>{row.kind === 'add' ? '+' : row.kind === 'del' ? '−' : ''}</span>
                <span className="c"><RowText text={row.text} tokens={tokens?.get(position)} changed={inline.get(position)} /></span>
                {notes && anchor && (
                  <button
                    type="button"
                    className="note-btn"
                    tabIndex={-1}
                    aria-label={label}
                    title={label}
                    disabled={disabled}
                    onClick={(event) => {
                      event.stopPropagation();
                      openNoteFor(row, position);
                    }}
                  >
                    <PlusIcon className="h-3.5 w-3.5" aria-hidden />
                  </button>
                )}
              </div>
              {note && !composing && notes && <SavedNote note={note} notes={notes} />}
              {composing && notes && anchor && (
                <NoteComposer
                  line={anchor.line}
                  removed={anchor.side === 'old'}
                  initial={note?.text ?? ''}
                  notes={notes}
                />
              )}
            </div>
          );
        })}
        {hidden > 0 && (
          <button
            type="button"
            className="block w-full border-t border-border-subtle bg-surface-base px-4 py-2 text-start text-body-sm font-semibold text-accent-primary hover:bg-surface-hover"
            onClick={() => setLimit((current) => current + ROW_LIMIT)}
          >
            {t('lines.showMore', { count: hidden })}
          </button>
        )}
      </div>
    </section>
  );
}

/** The side and line a note on [row] would attach to: the proposal's line, or the removed one. */
function anchorOf(row: DiffRow): { side: 'old' | 'new'; line: number; key: string } | null {
  if (row.kind === 'del' && row.oldNo !== null) return { side: 'old', line: row.oldNo, key: noteKey('old', row.oldNo) };
  if (row.newNo !== null) return { side: 'new', line: row.newNo, key: noteKey('new', row.newNo) };
  return null;
}

/** The anchor of a row with no number, for a comment only: negative, and different for each row of the diff. */
function unnumberedAnchor(row: DiffRow, cardIndex: number, position: number): { side: 'old' | 'new'; line: number; key: string } {
  const side = row.kind === 'del' ? 'old' : 'new';
  const line = -(cardIndex * 100000 + position + 1);
  return { side, line, key: noteKey(side, line) };
}

function commentLabel(t: (key: string, options?: Record<string, unknown>) => string, line: number): string {
  return line > 0 ? t('comment.add', { line }) : t('comment.addNoLine');
}

/**
 * A line's text, in colour once its tokens are ready (the tokens join up to the same text), with the
 * ranges that changed inside an edited line marked. A marked piece is still a direct child of the
 * line, so the theme's syntax colour reaches it as it reaches the others.
 */
function RowText({ text, tokens, changed }: { text: string; tokens?: readonly DiffToken[]; changed?: readonly TextRange[] }) {
  const coloured = tokens !== undefined && tokens.map((token) => token.content).join('') === text;
  if (!coloured && !changed) return <>{text}</>;
  const pieces = coloured ? tokens.map((token) => ({ content: token.content, style: token.htmlStyle })) : [{ content: text }];
  return (
    <>
      {markPieces(pieces, changed ?? []).map((piece, position) => (
        <span key={position} className={piece.changed ? 'chg' : undefined} style={tokenStyle(piece.style)}>{piece.content}</span>
      ))}
    </>
  );
}

function rowLabel(t: (key: string, options?: Record<string, unknown>) => string, row: DiffRow): string {
  const kind = row.kind === 'add' ? t('row.added') : row.kind === 'del' ? t('row.removed') : t('row.unchanged');
  const line = row.kind === 'del' ? row.oldNo : row.newNo;
  return line === null ? `${kind}: ${row.text}` : t('row.aria', { line, kind, text: row.text });
}

interface AnswerProps {
  number: number;
  decision: HunkDecision | undefined;
  disabled: boolean;
  onKeep: () => void;
  onUndo: () => void;
  onReset: () => void;
}

/** The right end of a card header: Reject and Accept, or what was answered and how to take it back. */
function HunkAnswer({ number, decision, disabled, onKeep, onUndo, onReset }: AnswerProps) {
  const { t } = useTranslation('review');

  if (decision === undefined) {
    return (
      <>
        <Button variant="line" size="sm"
          disabled={disabled}
          aria-label={t('hunk.rejectAria', { number })}
          onClick={onUndo}
        >
          {t('hunk.reject')}
        </Button>
        <Button variant="primary" size="sm"
          disabled={disabled}
          aria-label={t('hunk.acceptAria', { number })}
          onClick={onKeep}
        >
          {t('hunk.accept')}
        </Button>
      </>
    );
  }

  return (
    <>
      <span
        className={`inline-flex items-center gap-1 text-body-sm font-semibold ${
          decision === 'keep' ? 'text-accent-primary' : 'text-text-secondary'
        }`}
      >
        {decision === 'keep' && <CheckIcon className="h-3.5 w-3.5" aria-hidden />}
        {decision === 'keep' ? t('hunk.accepted') : t('hunk.rejected')}
      </span>
      <Button variant="quiet" size="sm"
        disabled={disabled}
        aria-label={t('hunk.undoAria', { number })}
        onClick={onReset}
      >
        {t('hunk.undo')}
      </Button>
    </>
  );
}

function SavedNote({ note, notes }: { note: LineNote; notes: LineNotes }) {
  const { t } = useTranslation('review');
  return (
    <div className="review-note" data-testid="review-note">
      <div className="flex items-center gap-1.5 text-body-sm font-semibold text-accent-primary">
        <ChatBubbleLeftIcon className="h-3.5 w-3.5" aria-hidden />
        {note.side === 'old' ? t('note.titleRemoved', { line: note.line }) : t('note.title', { line: note.line })}
        <span className="flex-1" />
        <button
          type="button"
          className="h-[24px] rounded-md px-2 text-label font-semibold text-text-secondary hover:bg-surface-hover"
          onClick={() => notes.openComposer({ side: note.side, line: note.line, excerpt: note.excerpt })}
        >
          {t('note.edit')}
        </button>
        <button
          type="button"
          className="h-[24px] rounded-md px-2 text-label font-semibold text-text-secondary hover:bg-surface-hover"
          onClick={() => notes.removeNote(note.id)}
        >
          {t('note.remove')}
        </button>
      </div>
      <p className="m-0 whitespace-pre-wrap text-title leading-[1.45] text-text-primary" dir="auto">{note.text}</p>
    </div>
  );
}

function NoteComposer({ line, removed, initial, notes }: { line: number; removed: boolean; initial: string; notes: LineNotes }) {
  const { t } = useTranslation('review');
  const [text, setText] = useState(initial);
  const field = useRef<HTMLTextAreaElement>(null);
  const labelId = useId();

  useEffect(() => {
    field.current?.focus();
  }, []);

  const toComposer = notes.toComposer === true;
  const title = toComposer
    ? line <= 0 ? t('comment.titleNoLine') : removed ? t('comment.titleRemoved', { line }) : t('comment.title', { line })
    : removed ? t('note.titleRemoved', { line }) : t('note.title', { line });

  return (
    <div className="review-note" data-testid="review-note-composer" data-line-comment={toComposer || undefined}>
      <div id={labelId} className="flex items-center gap-1.5 text-body-sm font-semibold text-accent-primary">
        <ChatBubbleLeftIcon className="h-3.5 w-3.5" aria-hidden />
        {title}
      </div>
      <textarea
        ref={field}
        rows={2}
        value={text}
        dir="auto"
        aria-labelledby={labelId}
        placeholder={toComposer ? t('comment.placeholder') : t('note.placeholder')}
        className="w-full resize-none rounded-lg border border-border-control bg-surface-raised px-2.5 py-1.5 text-title leading-[1.45] text-text-primary outline-none focus:border-border-focus focus:ring-2 focus:ring-accent-primary-subtle"
        onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => {
          // A comment box can sit anywhere a diff is drawn, with no sheet around it to own the key.
          if (toComposer && event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            notes.closeComposer();
            return;
          }
          // Enter alone is a new line; the modifier saves, as it sends in the composer.
          if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            event.stopPropagation();
            notes.saveNote(text);
          }
        }}
      />
      <div className="flex flex-wrap items-center justify-end gap-1.5">
        <span className="me-auto basis-full text-label text-text-secondary">{toComposer ? t('comment.composerHint') : t('note.hint')}</span>
        <button
          type="button"
          className="min-h-[32px] rounded-md px-2.5 text-body-sm font-semibold text-text-secondary hover:bg-surface-hover"
          onClick={notes.closeComposer}
        >
          {t('note.cancel')}
        </button>
        <Button variant="primary" size="lg"
          disabled={toComposer && !text.trim()}
          onClick={() => notes.saveNote(text)}
        >
          {toComposer ? t('comment.save') : initial ? t('note.update') : t('note.save')}
        </Button>
      </div>
    </div>
  );
}
