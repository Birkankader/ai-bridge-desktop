import { useMemo, useState } from 'react';
import { FlagIcon, PencilSquareIcon, TrashIcon, XMarkIcon } from '@heroicons/react/24/outline';
import { Button, ICON_BUTTON_CLASS } from '@/components/Button';
import { Dialog } from '@/components/Dialog';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import {
  HAND, notesOn, PEN_COLORS, PENS, SIDES, type Board, type BoardAction, type BoardNote, type BoardSide, type Pen,
} from './room/whiteboard';

interface Props {
  board: Board;
  /** The whiteboard that was walked up to or clicked, and the face of it that is shown. */
  id: number;
  side: BoardSide;
  me: string | null;
  locale: string;
  /** Why the user cannot write now, or null when they can. */
  blocked: string | null;
  /** Turns to the other face. */
  onSide: (side: BoardSide) => void;
  /** Asks the office server; resolves to why not, or null once it is done. */
  onAct: (action: BoardAction) => Promise<string | null>;
  onClose: () => void;
}

const NOTE_BUTTON = 'grid h-6 w-6 shrink-0 cursor-pointer place-items-center rounded-[6px] border-0 bg-transparent text-[#5b616b] hover:bg-black/10 disabled:cursor-default disabled:opacity-50';

/**
 * A whiteboard of the office opened at one of its faces: what is written there with who wrote it and when,
 * a line of one's own to add, one's own to wipe off and anyone else's to report. The office server keeps
 * the rules, and one from before the back has the front alone.
 */
export function WhiteboardDialog({ board, id, side, me, locale, blocked, onSide, onAct, onClose }: Props) {
  const { t } = useTranslation('office');
  const [text, setText] = useState('');
  const [pen, setPen] = useState<Pen>('black');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [reported, setReported] = useState<ReadonlySet<number>>(new Set());
  const when = useMemo(() => new Intl.DateTimeFormat(locale, { weekday: 'short', hour: '2-digit', minute: '2-digit' }), [locale]);
  const notes = notesOn(board, id, side);
  const mine = board.notes.filter(note => note.by === me).length;
  const length = [...text.trim()].length;
  const full = notes.length >= board.maxNotes
    ? t('whiteboard.refused.boardFull')
    : mine >= board.maxEach ? t('whiteboard.refused.tooManyNotes', { count: board.maxEach }) : null;
  const why = blocked ?? full;

  const ask = async (action: BoardAction): Promise<boolean> => {
    setBusy(true);
    setError(null);
    try {
      const refused = await onAct(action);
      setError(refused);
      return refused === null;
    } finally {
      setBusy(false);
    }
  };
  const write = async () => {
    if (busy || why !== null || length === 0 || length > board.maxChars) return;
    if (await ask({ action: 'write', board: id, side, text: text.trim(), pen })) setText('');
  };
  const report = async (note: BoardNote) => {
    if (await ask({ action: 'report', id: note.id })) setReported(current => new Set([...current, note.id]));
  };

  return (
    <Dialog
      label={t('whiteboard.title')}
      onClose={onClose}
      className="flex w-full max-w-xl flex-col overflow-hidden rounded-[14px] border border-border-default bg-surface-raised shadow-lg"
    >
      <header className="flex shrink-0 items-start gap-3 px-5 pb-3 pt-5">
        <span aria-hidden="true" className="grid h-9 w-9 shrink-0 place-items-center rounded-full bg-accent-primary-subtle text-accent-primary-hover">
          <PencilSquareIcon className="h-5 w-5" />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="m-0 text-base font-semibold leading-snug text-text-primary">{t('whiteboard.title')}</h2>
          <p className="m-0 mt-0.5 text-xs text-text-tertiary">{t('whiteboard.subtitle', { count: board.days })}</p>
        </div>
        <button type="button" className={ICON_BUTTON_CLASS} onClick={onClose} aria-label={t('whiteboard.close')} title={t('whiteboard.close')}>
          <XMarkIcon className="h-4 w-4" aria-hidden="true" />
        </button>
      </header>

      {board.sides && (
        <Tabs
          look="segmented"
          size="sm"
          label={t('whiteboard.side')}
          value={side}
          onSelect={next => {
            setError(null);
            onSide(next);
          }}
          items={SIDES.map(face => {
            const count = notesOn(board, id, face).length;
            return { id: face, label: count > 0 ? `${t(`whiteboard.sides.${face}`)} · ${count}` : t(`whiteboard.sides.${face}`) };
          })}
          className="mx-5 mb-2.5 self-start"
        />
      )}

      {/* The board itself is white and its pens keep their colours in every theme. */}
      <ul className="mx-5 mb-3 mt-0 grid max-h-[46vh] min-h-[9rem] list-none grid-cols-1 content-start gap-x-5 gap-y-3 overflow-y-auto rounded-[10px] border-4 border-solid border-[#c9ced6] bg-[#fbfbf8] p-4 sm:grid-cols-2">
        {notes.length === 0 && <li className="col-span-full self-center py-8 text-center text-sm text-[#5b616b]">{t(board.sides ? 'whiteboard.emptySide' : 'whiteboard.empty')}</li>}
        {notes.map(note => (
          <li key={note.id} className="min-w-0">
            <p className="m-0 select-text break-words text-lg leading-snug" style={{ color: PEN_COLORS[note.pen], fontFamily: HAND }}>{note.text}</p>
            <div className="mt-0.5 flex items-center gap-1 text-caption text-[#5b616b]">
              <span className="min-w-0 truncate">{note.by === me ? t('whiteboard.you') : note.name}</span>
              <span className="shrink-0">· {when.format(note.at)}</span>
              {note.by !== me && (
                <button
                  type="button"
                  className={`${NOTE_BUTTON} ms-auto`}
                  disabled={busy || reported.has(note.id)}
                  onClick={() => void report(note)}
                  title={t(reported.has(note.id) ? 'whiteboard.reported' : 'whiteboard.report')}
                  aria-label={t(reported.has(note.id) ? 'whiteboard.reportedOf' : 'whiteboard.reportOf', { name: note.name })}
                >
                  <FlagIcon className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              )}
              {note.erasable && (
                <button
                  type="button"
                  className={`${NOTE_BUTTON} ${note.by === me ? 'ms-auto' : ''}`}
                  disabled={busy}
                  onClick={() => void ask({ action: 'erase', id: note.id })}
                  title={t('whiteboard.erase')}
                  aria-label={t('whiteboard.eraseOf', { text: note.text })}
                >
                  <TrashIcon className="h-3.5 w-3.5" aria-hidden="true" />
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>

      <form
        className="mx-5 mb-5 flex flex-col gap-2"
        onSubmit={event => {
          event.preventDefault();
          void write();
        }}
      >
        <div className="flex items-center gap-2">
          <input
            type="text"
            value={text}
            onChange={event => setText(event.target.value)}
            placeholder={t('whiteboard.placeholder')}
            aria-label={t('whiteboard.placeholder')}
            disabled={why !== null}
            className="h-8 min-w-0 flex-1 rounded-[8px] border border-border-default bg-surface-base px-2.5 text-sm text-text-primary placeholder:text-text-tertiary disabled:opacity-60"
          />
          <Button type="submit" size="lg" variant="primary" disabled={busy || why !== null || length === 0 || length > board.maxChars}>
            {t('whiteboard.write')}
          </Button>
        </div>
        <div className="flex items-center gap-2 text-caption text-text-tertiary">
          <span role="radiogroup" aria-label={t('whiteboard.pen')} className="flex items-center gap-1.5">
            {PENS.map(color => (
              <label key={color} title={t(`whiteboard.pens.${color}`)} className="grid cursor-pointer">
                <input
                  type="radio"
                  name="office-board-pen"
                  className="peer sr-only"
                  checked={pen === color}
                  onChange={() => setPen(color)}
                  aria-label={t(`whiteboard.pens.${color}`)}
                />
                <span
                  aria-hidden="true"
                  className="h-5 w-5 rounded-full border-2 border-solid border-surface-raised outline outline-1 outline-border-default peer-checked:outline-2 peer-checked:outline-accent-primary peer-focus-visible:outline-2 peer-focus-visible:outline-accent-primary"
                  style={{ background: PEN_COLORS[color] }}
                />
              </label>
            ))}
          </span>
          <span className="min-w-0 flex-1">{t('whiteboard.rules')}</span>
          <span className={`shrink-0 tabular-nums ${length > board.maxChars ? 'text-state-error-fg' : ''}`}>{length}/{board.maxChars}</span>
        </div>
        {(error ?? why) && <p role="alert" className="m-0 text-xs text-state-error-fg">{error ?? why}</p>}
      </form>
    </Dialog>
  );
}
