import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type KeyboardEvent, type RefObject } from 'react';
import { BookmarkIcon as BookmarkOutline } from '@heroicons/react/24/outline';
import { BookmarkIcon, CheckIcon, ChevronDownIcon, PlusIcon, TrashIcon } from '@heroicons/react/16/solid';
import { layerZIndex, useDismissableLayer } from '@/components/Dialog';
import { Portal } from '@/components/Portal';
import { useTranslation } from '@/i18n';
import type { JiraSavedQuery } from '@/shared';
import { BTN_ICON, BTN_LINE, BTN_PRIMARY, BTN_QUIET, FIELD } from './boardLook';
import { useBoardActions } from './useBoard';

/** The longest name the core keeps for a saved query. */
const NAME_MAX = 80;
const EDGE = 8;
const GAP = 6;

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function same(a: string, b: string): boolean {
  return a.trim() === b.trim();
}

/** The page's CSS zoom (the UI zoom level); the panel is drawn inside it. */
function pageZoom(): number {
  return parseFloat(document.documentElement.style.zoom) || 1;
}

/**
 * The saved queries, behind a button in the JQL field's own frame. The button names the saved
 * query the board is asking now, when it is one. Its panel lists them (one click makes a query
 * the board's), deletes one after a second, separate click, and saves what is in the field under
 * a name; a name that exists is replaced, and the panel says so before the click.
 */
export function SavedQueries({ queries, jql, draft, onChoose }: {
  queries: JiraSavedQuery[];
  /** The board's JQL now: the saved query that equals it is marked. */
  jql: string | null;
  /** What is in the JQL field: this is what "Save this query" saves. */
  draft: string;
  onChoose: (query: JiraSavedQuery) => void;
}) {
  const { t } = useTranslation('board');
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const current = jql === null ? null : queries.find(query => same(query.jql, jql)) ?? null;
  const label = current ? t('saved.buttonCurrent', { name: current.name }) : t('saved.button');
  const Mark = current ? BookmarkIcon : BookmarkOutline;

  return (
    <>
      <button
        ref={trigger}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label={label}
        title={label}
        data-saved-queries={queries.length}
        data-current={current ? '' : undefined}
        onClick={() => setOpen(value => !value)}
        className="board-saved"
      >
        <Mark width={14} height={14} className="board-saved__mark shrink-0" aria-hidden="true" />
        {current && <span className="board-saved__name" aria-hidden="true">{current.name}</span>}
        <ChevronDownIcon width={12} height={12} className="board-saved__chevron shrink-0" aria-hidden="true" />
      </button>
      {open && (
        <Panel
          trigger={trigger}
          queries={queries}
          current={current}
          draft={draft}
          onChoose={query => { setOpen(false); onChoose(query); }}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}

function Panel({ trigger, queries, current, draft, onChoose, onClose }: {
  trigger: RefObject<HTMLButtonElement>;
  queries: JiraSavedQuery[];
  current: JiraSavedQuery | null;
  draft: string;
  onChoose: (query: JiraSavedQuery) => void;
  onClose: () => void;
}) {
  const { t } = useTranslation('board');
  const actions = useBoardActions();
  const root = useRef<HTMLDivElement>(null);
  const nameInput = useRef<HTMLInputElement>(null);
  const text = draft.trim();
  const canSave = text !== '';
  // The saved query that already holds this JQL: saving again would only rename nothing.
  const holder = queries.find(query => same(query.jql, text)) ?? null;
  // With nothing saved yet the form is what the panel is for, so it is open already.
  const [form, setForm] = useState(queries.length === 0 && canSave);
  const [name, setName] = useState(holder?.name ?? '');
  const [confirming, setConfirming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const [resized, setResized] = useState(0);
  // Where focus goes once the list has changed under it: a saved query's row, or the panel.
  const [focusOn, setFocusOn] = useState<string | null>(null);

  const depth = useDismissableLayer({ root, onClose, modal: true, initialFocus: nameInput, trigger });

  // Under the button, its end edge on the button's; above it when there is no room below.
  useLayoutEffect(() => {
    const anchor = trigger.current;
    const panel = root.current;
    if (!anchor || !panel) return;
    const zoom = pageZoom();
    const box = anchor.getBoundingClientRect();
    const width = panel.offsetWidth * zoom;
    const height = panel.offsetHeight * zoom;
    const rtl = getComputedStyle(anchor).direction === 'rtl';
    const start = rtl ? box.left : box.right - width;
    const left = Math.max(EDGE, Math.min(start, window.innerWidth - width - EDGE));
    const below = box.bottom + GAP;
    const above = box.top - GAP - height;
    const top = below + height > window.innerHeight - EDGE && above >= EDGE ? above : below;
    setPosition({ left: left / zoom, top: top / zoom });
  }, [trigger, form, confirming, queries.length, error, resized]);

  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (root.current?.contains(target) || trigger.current?.contains(target)) return;
      onClose();
    };
    // Placed again, not closed: a phone's keyboard resizes the window the moment the name is typed.
    const onResize = () => setResized(count => count + 1);
    document.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('resize', onResize);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('resize', onResize);
    };
  }, [onClose, trigger]);

  useEffect(() => {
    if (form) nameInput.current?.focus();
  }, [form]);
  useEffect(() => {
    if (focusOn === null) return;
    const rows = Array.from(root.current?.querySelectorAll<HTMLElement>('[data-saved-query]') ?? []);
    const row = focusOn ? rows.find(each => each.dataset.savedQuery === focusOn)?.querySelector<HTMLElement>('button') : null;
    (row ?? root.current?.querySelector<HTMLElement>('[data-saved-open-form]:not(:disabled)') ?? root.current)?.focus();
    setFocusOn(null);
  }, [focusOn, queries]);
  // The confirmation takes focus, so Enter answers it and a stray second click does not.
  useEffect(() => {
    if (confirming) root.current?.querySelector<HTMLElement>('[data-saved-confirm]')?.focus();
  }, [confirming]);

  const wanted = name.trim().toLocaleLowerCase();
  // The core compares names without case: so does the warning.
  const replaces = wanted ? queries.find(query => query.name.trim().toLocaleLowerCase() === wanted) ?? null : null;

  const openForm = () => {
    setName(holder?.name ?? '');
    setError('');
    setConfirming(null);
    setForm(true);
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    // The panel is drawn in a portal, but React still hands its events to the JQL form around it.
    event.stopPropagation();
    const saved = name.trim();
    if (!saved || !canSave || busy) return;
    setBusy(true);
    setError('');
    try {
      const view = await actions.createQuery(saved, text);
      const made = view.jira.queries?.find(query => query.name.trim().toLocaleLowerCase() === saved.toLocaleLowerCase());
      setForm(false);
      setFocusOn(made?.id ?? '');
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  };
  const remove = async (query: JiraSavedQuery) => {
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      await actions.deleteQuery(query.id);
      setConfirming(null);
      setFocusOn('');
    } catch (caught) {
      setError(messageOf(caught));
    } finally {
      setBusy(false);
    }
  };
  // The arrows walk the list, as they would a menu; Tab still reaches everything.
  const onListKey = (event: KeyboardEvent<HTMLUListElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const rows = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[data-saved-choose]'));
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (at < 0 || rows.length === 0) return;
    event.preventDefault();
    rows[(at + (event.key === 'ArrowDown' ? 1 : rows.length - 1)) % rows.length].focus();
  };

  return (
    <Portal>
      <div
        ref={root}
        role="dialog"
        aria-label={t('saved.title')}
        tabIndex={-1}
        data-saved-panel=""
        // Placed before the first paint (a layout effect), and never hidden: a hidden panel refuses focus.
        style={{ left: position?.left ?? 0, top: position?.top ?? 0, zIndex: layerZIndex(depth) }}
        className="board-saved-panel fixed flex flex-col border border-border-default bg-surface-overlay focus:outline-none"
      >
        <h2 className="board-section__title px-3 pb-1.5 pt-2.5">{t('saved.title')}</h2>
        {queries.length === 0 && <p className="px-3 pb-2.5 text-[13px] leading-relaxed text-text-secondary">{t('saved.empty')}</p>}
        {queries.length > 0 && (
          <ul className="board-saved-panel__list min-h-0 overflow-y-auto px-1.5 pb-1.5" onKeyDown={onListKey}>
            {queries.map(query => {
              const isCurrent = current?.id === query.id;
              if (confirming === query.id) {
                return (
                  <li key={query.id} data-saved-query={query.id} role="group" aria-label={t('saved.deleteAsk', { name: query.name })} className="board-saved-row" data-confirming="">
                    <span className="min-w-0 flex-1 truncate ps-2 text-[13px] text-text-primary" title={query.name}>{t('saved.deleteAsk', { name: query.name })}</span>
                    {/* Cancel sits where the bin was, so a double click on the bin lands on it. */}
                    <button type="button" data-saved-confirm="" disabled={busy} onClick={() => void remove(query)} className={`${BTN_LINE} board-saved-row__delete`}>
                      {t('saved.delete')}
                    </button>
                    <button type="button" onClick={() => { setConfirming(null); setFocusOn(query.id); }} className={BTN_QUIET}>{t('cancel')}</button>
                  </li>
                );
              }
              return (
                <li key={query.id} data-saved-query={query.id} className="board-saved-row" data-current={isCurrent ? '' : undefined}>
                  <button type="button" data-saved-choose="" aria-current={isCurrent ? 'true' : undefined} onClick={() => onChoose(query)} className="board-saved-row__choose">
                    <span className="board-saved-row__check" aria-hidden="true">{isCurrent && <CheckIcon width={14} height={14} />}</span>
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[13px] font-medium text-text-primary">
                        {query.name}
                        {isCurrent && <span className="sr-only"> ({t('saved.current')})</span>}
                      </span>
                      <span className="block truncate font-mono text-[11px] leading-4 text-text-tertiary" dir="ltr" title={query.jql}>{query.jql}</span>
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => { setError(''); setConfirming(query.id); }}
                    aria-label={t('saved.deleteNamed', { name: query.name })}
                    title={t('saved.deleteNamed', { name: query.name })}
                    className={`${BTN_ICON} board-saved-row__bin`}
                  >
                    <TrashIcon width={14} height={14} aria-hidden="true" />
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        <div className="board-saved-panel__foot shrink-0 p-2.5">
          {form ? (
            <form onSubmit={submit} className="space-y-2" data-saved-form="">
              <p className="board-label">{t('saved.save')}</p>
              <p className="board-saved-panel__jql" dir="ltr" title={text}>{text}</p>
              <label htmlFor="board-saved-name" className="board-hint block !text-text-secondary">{t('saved.name')}</label>
              <input
                ref={nameInput}
                id="board-saved-name"
                value={name}
                onChange={event => setName(event.target.value)}
                placeholder={t('saved.namePlaceholder')}
                maxLength={NAME_MAX}
                autoComplete="off"
                spellCheck={false}
                aria-describedby={replaces ? 'board-saved-replaces' : undefined}
                className={FIELD}
              />
              {replaces && <p id="board-saved-replaces" className="board-note px-2.5 py-1.5 text-[11px] leading-snug" data-tone="caution">{t('saved.replaces', { name: replaces.name })}</p>}
              {error && <p role="alert" className="board-note whitespace-pre-wrap px-2.5 py-1.5 text-[11px] leading-snug" data-tone="blocked">{error}</p>}
              <div className="flex justify-end gap-1.5 pt-0.5">
                <button type="button" onClick={() => { setForm(false); setError(''); setFocusOn(''); }} className={BTN_QUIET}>{t('cancel')}</button>
                <button type="submit" disabled={!name.trim() || busy} className={BTN_PRIMARY}>
                  {replaces ? t('saved.replace') : t('saved.saveAction')}
                </button>
              </div>
            </form>
          ) : (
            <>
              {error && <p role="alert" className="board-note mb-2 whitespace-pre-wrap px-2.5 py-1.5 text-[11px] leading-snug" data-tone="blocked">{error}</p>}
              <button type="button" onClick={openForm} disabled={!canSave} className={`${BTN_LINE} w-full`} data-saved-open-form="">
                <PlusIcon width={14} height={14} aria-hidden="true" />
                {t('saved.save')}
              </button>
              {!canSave && <p className="board-hint mt-1.5 text-center">{t('saved.needsJql')}</p>}
            </>
          )}
        </div>
      </div>
    </Portal>
  );
}
