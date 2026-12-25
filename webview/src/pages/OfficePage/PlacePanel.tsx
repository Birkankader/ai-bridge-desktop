import { useEffect } from 'react';
import { ArrowUturnLeftIcon, ArrowUturnRightIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import { formatTokens } from './officeTypes';
import type { PlaceHandle } from './room/OfficeScene';
import { TURN_STEP } from './room/places';

/** How far an arrow key moves the thing in the lounge, in metres; Shift for the bigger step. */
export const PLACE_STEP = 0.1;
export const PLACE_BIG_STEP = 0.5;

interface Props {
  /** What moves the thing in the room; null for a moment while the room starts or ends placing. */
  handle: PlaceHandle | null;
  /** The catalog's id of the thing. */
  item: string;
  /** Its price while it is still to buy; absent when it is the user's own already. */
  price?: number;
  /** The user's balance, to say what is left after buying. */
  balance: number;
  locale: string;
  busy: boolean;
  error: string | null;
  onConfirm: () => void;
  onCancel: () => void;
  /** Where it stands now, among the desks or in the lounge; null while the room cannot say. */
  floor?: 'office' | 'lounge' | null;
}

/** Keys that are the user's own writing, not a move of the thing. */
function typing(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  return target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName);
}

/**
 * What the keys do while a thing is placed: arrows move it as the screen shows the floor (Shift for
 * bigger steps), Q and E turn it, Escape cancels.
 */
export function placeKey(event: Pick<KeyboardEvent, 'key' | 'shiftKey'>): { move: [number, number] } | { turn: number } | 'cancel' | null {
  const step = event.shiftKey ? PLACE_BIG_STEP : PLACE_STEP;
  switch (event.key) {
    case 'ArrowLeft': return { move: [-step, 0] };
    case 'ArrowRight': return { move: [step, 0] };
    case 'ArrowUp': return { move: [0, step] };
    case 'ArrowDown': return { move: [0, -step] };
    case 'q': case 'Q': return { turn: TURN_STEP };
    case 'e': case 'E': return { turn: -TURN_STEP };
    case 'Escape': return 'cancel';
    default: return null;
  }
}

/**
 * The controls of placing a thing in the office, among the desks or in its lounge, in the side panel:
 * where it stands, turn buttons, what it costs, and Buy (or Save, for a thing the user owns already)
 * and Cancel. The room does the moving; this only asks, and listens for the keys.
 */
export function PlacePanel({ handle, item, price, balance, locale, busy, error, onConfirm, onCancel, floor = null }: Props) {
  const { t } = useTranslation('office');
  const name = t(`shop.items.${item}`, { defaultValue: item });
  const buying = price !== undefined;
  const tokens = (n: number) => formatTokens(n, locale);

  useEffect(() => {
    if (!handle) return undefined;
    const onKey = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.defaultPrevented || typing(event.target)) return;
      const action = placeKey(event);
      if (!action) return;
      event.preventDefault();
      if (action === 'cancel') onCancel();
      else if ('move' in action) handle.move(action.move[0], action.move[1]);
      else handle.turn(action.turn);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [handle, onCancel]);

  const ready = handle !== null && !busy;
  return (
    <section aria-labelledby="office-place-title" className="flex min-h-0 flex-col gap-3">
      <h2 id="office-place-title" className="m-0 text-sm font-semibold text-text-primary">
        {t(buying ? 'place.title' : 'place.moveTitle', { name })}
      </h2>
      <p className="m-0 text-xs leading-relaxed text-text-secondary">{t('place.hint')}</p>
      {floor && (
        <Tabs
          items={[
            { id: 'office', label: t('place.office') },
            { id: 'lounge', label: t('place.lounge') },
          ]}
          value={floor}
          onSelect={next => handle?.toFloor(next)}
          label={t('place.where')}
          look="segmented"
          size="sm"
          fill
        />
      )}
      <div className="flex gap-2">
        <Button variant="line" size="sm" className="flex-1" disabled={!ready} onClick={() => handle?.turn(TURN_STEP)}>
          <ArrowUturnLeftIcon className="h-4 w-4" aria-hidden="true" />{t('arrange.turnLeft')}
        </Button>
        <Button variant="line" size="sm" className="flex-1" disabled={!ready} onClick={() => handle?.turn(-TURN_STEP)}>
          <ArrowUturnRightIcon className="h-4 w-4" aria-hidden="true" />{t('arrange.turnRight')}
        </Button>
      </div>
      {buying && price > 0 && (
        <p className="m-0 text-xs text-text-secondary">
          {t('shop.confirm', { price: tokens(price), after: tokens(balance - price) })}
        </p>
      )}
      <p className="m-0 text-caption leading-snug text-text-tertiary">{t('place.everyone')}</p>

      {error && <p role="alert" className="m-0 text-xs text-state-error-fg">{error}</p>}

      <div className="sticky -bottom-4 -mx-4 -mb-4 flex gap-2 border-t border-border-default bg-surface-sunken/95 px-4 py-3 backdrop-blur-sm">
        <Button variant="quiet" size="md" className="flex-1" disabled={busy} onClick={onCancel}>
          {t('arrange.cancel')}
        </Button>
        <Button variant="primary" size="md" className="flex-1" disabled={!ready} onClick={onConfirm}>
          {!buying ? t('arrange.save') : price > 0 ? t('shop.buy', { price: tokens(price) }) : t('shop.buyFree')}
        </Button>
      </div>
    </section>
  );
}
