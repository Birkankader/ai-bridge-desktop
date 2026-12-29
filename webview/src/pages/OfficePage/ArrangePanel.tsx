import { useEffect } from 'react';
import { ArchiveBoxArrowDownIcon, ArrowUturnLeftIcon, ArrowUturnRightIcon, PlusIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import type { ArrangeHandle } from './room/arrange';
import { baseSlot, copyNumber, type DeskKey } from './room/deskKeys';
import { BIG_STEP, STEP, TURN_STEP } from './room/places';

interface Props {
  /** What moves the things in the room; null for a moment while the room starts or ends it. */
  handle: ArrangeHandle | null;
  /** The slots whose thing stands on the desk. */
  slots: readonly DeskKey[];
  selected: DeskKey | null;
  /** Whether the desk stands anywhere but where it is kept. */
  dirty: boolean;
  busy: boolean;
  error: string | null;
  /** Per place, the name of the user's own thing there. What every desk comes with has none and cannot be taken off. */
  own?: Readonly<Record<string, string>>;
  /** Things the user has that are not on the desk, each by its id in the shop and its name, and whether the desk has room for it. */
  spare?: readonly { item: string; name: string; fits: boolean }[];
  /** Takes a thing off the desk, and puts one of the spare ones on it; at once, whatever is saved after. */
  onTakeOff?: (slot: DeskKey) => void;
  onPutOn?: (item: string) => void;
  onSave: () => void;
  onCancel: () => void;
}

/** Keys that are the user's own writing, not a move of a thing on the desk. */
function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
}

/** Whether Tab belongs to the room: nothing is focused, or the room is. Else it walks the panel. */
function roomHasFocus(): boolean {
  const active = document.activeElement;
  return !active || active === document.body || !!active.closest('.office-room');
}

/** Whether a key takes the chosen thing off the desk. */
export function isTakeOffKey(key: string): boolean {
  return key === 'Delete' || key === 'Backspace';
}

/** The name of a thing on the desk by its key: its slot's, with its number for a second of a kind and more. */
export function slotName(t: (key: string, options?: Record<string, unknown>) => string, key: DeskKey): string {
  const slot = baseSlot(key);
  if (!slot) return key;
  const name = t(`arrange.slot.${slot}`);
  const number = copyNumber(key);
  return number > 1 ? t('arrange.copy', { name, number }) : name;
}

/**
 * What the keys do while a desk is arranged: arrows move the chosen thing (Shift for bigger steps), Q
 * and E turn it, Tab and Shift+Tab choose the next and the previous, Escape cancels. A pure choice of
 * what to do, so the panel and its test read the same table.
 */
export function arrangeKey(
  event: Pick<KeyboardEvent, 'key' | 'shiftKey'>,
  slots: readonly DeskKey[],
  selected: DeskKey | null,
): { move: [number, number] } | { turn: number } | { select: DeskKey | null } | 'cancel' | null {
  const step = event.shiftKey ? BIG_STEP : STEP;
  switch (event.key) {
    case 'ArrowLeft': return { move: [-step, 0] };
    case 'ArrowRight': return { move: [step, 0] };
    case 'ArrowUp': return { move: [0, step] };
    case 'ArrowDown': return { move: [0, -step] };
    case 'q': case 'Q': return { turn: TURN_STEP };
    case 'e': case 'E': return { turn: -TURN_STEP };
    case 'Escape': return 'cancel';
    case 'Tab': {
      if (slots.length === 0) return null;
      const at = selected ? slots.indexOf(selected) : -1;
      const next = event.shiftKey ? (at <= 0 ? slots.length - 1 : at - 1) : (at + 1) % slots.length;
      return { select: slots[next] };
    }
    default: return null;
  }
}

/**
 * The controls of arranging one's own desk, in the side panel: the things on the desk to choose from,
 * turn buttons, taking the chosen one off, the things that are not on the desk to put on it, a way back to
 * the standard places, and Save and Cancel. The room does the moving; this only asks, and listens for the keys.
 */
export function ArrangePanel({ handle, slots, selected, dirty, busy, error, own = {}, spare = [], onTakeOff, onPutOn, onSave, onCancel }: Props) {
  const { t } = useTranslation('office');

  useEffect(() => {
    if (!handle) return undefined;
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented || typing(event.target)) return;
      if (event.key === 'Tab' && !roomHasFocus()) return;
      if (isTakeOffKey(event.key)) {
        if (!selected || !own[selected] || !onTakeOff || busy) return;
        event.preventDefault();
        onTakeOff(selected);
        return;
      }
      const action = arrangeKey(event, slots, selected);
      if (!action) return;
      if (action === 'cancel') {
        event.preventDefault();
        onCancel();
      } else if ('select' in action) {
        event.preventDefault();
        handle.select(action.select);
      } else if (selected && 'move' in action) {
        event.preventDefault();
        handle.move(selected, action.move[0], action.move[1]);
      } else if (selected && 'turn' in action) {
        event.preventDefault();
        handle.turn(selected, action.turn);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [handle, slots, selected, own, busy, onTakeOff, onCancel]);

  const thingName = (key: DeskKey) => {
    const name = own[key];
    if (!name) return slotName(t, key);
    return copyNumber(key) > 1 ? t('arrange.copy', { name, number: copyNumber(key) }) : name;
  };
  const standard = selected !== null && !own[selected];
  const ready = handle !== null && !busy;
  return (
    <section aria-labelledby="office-arrange-title" className="flex min-h-0 flex-col gap-3">
      <h2 id="office-arrange-title" className="m-0 text-sm font-semibold text-text-primary">{t('arrange.title')}</h2>
      <p className="m-0 text-xs leading-relaxed text-text-secondary">{t('arrange.hint')}</p>

      <div className="space-y-1.5">
        <h3 className="m-0 text-xs font-medium text-text-secondary">{t('arrange.things')}</h3>
        <ul className="m-0 flex list-none flex-wrap gap-1 p-0">
          {slots.map(slot => (
            <li key={slot}>
              <button
                type="button"
                aria-pressed={selected === slot}
                disabled={!ready}
                onClick={() => handle?.select(selected === slot ? null : slot)}
                className={`rounded-full border px-2.5 py-0.5 text-2xs font-medium transition-colors ${selected === slot
                  ? 'border-accent-primary bg-accent-primary-subtle text-text-primary'
                  : 'border-border-subtle text-text-secondary hover:bg-surface-hover'}`}
              >
                {thingName(slot)}
              </button>
            </li>
          ))}
        </ul>
        <div className="flex gap-2">
          <Button variant="line" size="sm" className="flex-1" disabled={!ready || !selected} onClick={() => selected && handle?.turn(selected, TURN_STEP)}>
            <ArrowUturnLeftIcon className="h-4 w-4" aria-hidden="true" />{t('arrange.turnLeft')}
          </Button>
          <Button variant="line" size="sm" className="flex-1" disabled={!ready || !selected} onClick={() => selected && handle?.turn(selected, -TURN_STEP)}>
            <ArrowUturnRightIcon className="h-4 w-4" aria-hidden="true" />{t('arrange.turnRight')}
          </Button>
        </div>
        {onTakeOff && (
          <Button variant="line" size="sm" className="w-full" disabled={!ready || !selected || standard} onClick={() => selected && onTakeOff(selected)} title={t(standard ? 'arrange.standard' : 'arrange.takeOffTitle')}>
            <ArchiveBoxArrowDownIcon className="h-4 w-4" aria-hidden="true" />{t('shop.takeOff')}
          </Button>
        )}
      </div>

      {onPutOn && spare.length > 0 && (
        <div className="space-y-1.5">
          <h3 className="m-0 text-xs font-medium text-text-secondary">{t('arrange.spare')}</h3>
          <ul className="m-0 flex list-none flex-wrap gap-1 p-0">
            {spare.map(({ item, name, fits }) => (
              <li key={item}>
                <button
                  type="button"
                  disabled={!ready || !fits}
                  title={fits ? t('shop.putOn') : t('shop.noRoom')}
                  onClick={() => onPutOn(item)}
                  className="flex items-center gap-1 rounded-full border border-dashed border-border-default px-2.5 py-0.5 text-2xs font-medium text-text-secondary transition-colors hover:bg-surface-hover disabled:opacity-50"
                >
                  <PlusIcon className="h-3 w-3" aria-hidden="true" />{name}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}

      <Button variant="quiet" size="md" className="w-full" disabled={!ready} onClick={() => handle?.reset()}>
        {t('arrange.reset')}
      </Button>

      {error && <p role="alert" className="m-0 text-xs text-state-error-fg">{error}</p>}

      <div className="sticky -bottom-4 -mx-4 -mb-4 flex gap-2 border-t border-border-default bg-surface-sunken/95 px-4 py-3 backdrop-blur-sm">
        <Button variant="quiet" size="md" className="flex-1" disabled={busy} onClick={onCancel}>
          {t('arrange.cancel')}
        </Button>
        <Button variant="primary" size="md" className="flex-1" disabled={!ready || !dirty} onClick={onSave}>
          {t('arrange.save')}
        </Button>
      </div>
    </section>
  );
}
