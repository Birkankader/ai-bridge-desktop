import { useEffect, useMemo, useState } from 'react';
import { CheckCircleIcon, CubeIcon, ShoppingBagIcon, Squares2X2Icon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { formatTokens, type OfficeShop, type ShopItem } from './officeTypes';
import { DESK_SLOTS, itemSlot, type DeskSlot } from './room/items';
import { drawThumbnails, keptThumbnail } from './room/thumbnails';
import type { ShopOutcome } from './useOffice';

type Filter = DeskSlot | 'all';

interface Props {
  /** Null while the office server has no shop or has not answered. */
  shop: OfficeShop | null;
  connected: boolean;
  night: boolean;
  locale: string;
  selected: ShopItem | null;
  onSelect: (item: ShopItem | null) => void;
  buy: (item: string) => Promise<ShopOutcome>;
  equip: (slot: string, item: string | null) => Promise<ShopOutcome>;
  /** Starts arranging the user's desk; absent while the office server cannot keep an arrangement. */
  onArrange?: () => void;
}

/** The items of the shop this app can draw on a desk, in the order of the desk's slots. */
export function drawableItems(shop: OfficeShop | null): ShopItem[] {
  if (!shop) return [];
  const known = shop.items.filter(item => item.area !== 'room' && itemSlot(item.id) === item.slot);
  return DESK_SLOTS.flatMap(slot => known.filter(item => item.slot === slot));
}

export type ItemStanding = 'equipped' | 'owned' | 'affordable' | 'short';

export function itemStanding(shop: OfficeShop, item: ShopItem): ItemStanding {
  if (shop.equipped[item.slot] === item.id) return 'equipped';
  if (shop.owned.includes(item.id)) return 'owned';
  return shop.wallet.balance >= item.price ? 'affordable' : 'short';
}

/** The user's tokens to spend: the balance, what was earned and spent, and where tokens come from. */
export function WalletCard({ shop, locale }: { shop: OfficeShop; locale: string }) {
  const { t } = useTranslation('office');
  const tokens = (n: number) => formatTokens(n, locale);
  return (
    <div className="rounded-[12px] border border-border-subtle bg-surface-overlay p-3 shadow-token-sm">
      <h2 id="office-shop-title" className="m-0 flex items-center gap-2 text-xs font-medium text-text-secondary">
        <ShoppingBagIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />{t('shop.balance')}
      </h2>
      <p className="m-0 mt-1 text-2xl font-semibold tabular-nums text-text-primary" title={t('shop.exact', { tokens: shop.wallet.balance.toLocaleString(locale) })}>
        {tokens(shop.wallet.balance)} <span className="text-sm font-medium text-text-secondary">{t('shop.unit')}</span>
      </p>
      <p className="m-0 mt-1 text-caption text-text-tertiary">
        {t('shop.earned', { earned: tokens(shop.wallet.earned), spent: tokens(shop.wallet.spent) })}
      </p>
      <p className="m-0 mt-2 text-caption leading-snug text-text-tertiary">
        {t('shop.how', { days: shop.creditDays ?? 31 })}
      </p>
    </div>
  );
}

/**
 * The desk shop: the user's tokens to spend, the things for sale with a picture each, and what a
 * chosen one does: tried on the user's own desk in the room, bought after a second click, put on
 * the desk or taken off. Every purchase is the office server's; this only asks.
 */
export function ShopPanel({ shop, connected, night, locale, selected, onSelect, buy, equip, onArrange }: Props) {
  const { t } = useTranslation('office');
  const [filter, setFilter] = useState<Filter>('all');
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ tone: 'ok' | 'error'; text: string } | null>(null);
  const items = useMemo(() => drawableItems(shop), [shop]);
  const ids = useMemo(() => items.map(item => item.id), [items]);
  const [pictures, setPictures] = useState<Record<string, string>>({});

  useEffect(() => {
    const first: Record<string, string> = {};
    for (const id of ids) {
      const url = keptThumbnail(id, night);
      if (url) first[id] = url;
    }
    setPictures(first);
    const abort = new AbortController();
    void drawThumbnails(ids, night, (id, url) => {
      setPictures(previous => ({ ...previous, [id]: url }));
    }, abort.signal).catch(() => undefined);
    return () => abort.abort();
  }, [ids, night]);

  useEffect(() => {
    setConfirming(false);
  }, [selected?.id]);

  const tokens = (n: number) => formatTokens(n, locale);
  const name = (id: string) => t(`shop.items.${id}`, { defaultValue: id });

  if (!connected || !shop) {
    return (
      <section aria-labelledby="office-shop-title" className="space-y-2">
        <h2 id="office-shop-title" className="m-0 flex items-center gap-2 text-sm font-semibold text-text-primary">
          <ShoppingBagIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />{t('shop.title')}
        </h2>
        <p className="m-0 text-xs leading-relaxed text-text-secondary">{t(connected ? 'shop.noShop' : 'shop.notConnected')}</p>
      </section>
    );
  }

  const slots = DESK_SLOTS.filter(slot => items.some(item => item.slot === slot));
  const shown = filter === 'all' ? items : items.filter(item => item.slot === filter);
  const standing = selected ? itemStanding(shop, selected) : null;

  const act = async (run: () => Promise<ShopOutcome>, done: (outcome: ShopOutcome) => string | null) => {
    setBusy(true);
    setMessage(null);
    try {
      const outcome = await run();
      if (outcome.refused) {
        setMessage({ tone: 'error', text: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }) });
      } else {
        const text = done(outcome);
        if (text) setMessage({ tone: 'ok', text });
      }
    } catch (error) {
      setMessage({ tone: 'error', text: error instanceof Error ? error.message : String(error) });
    } finally {
      setBusy(false);
      setConfirming(false);
    }
  };

  const onBuy = (item: ShopItem) => act(() => buy(item.id), () => t('shop.bought', { name: name(item.id) }));
  const onPut = (item: ShopItem) => act(() => equip(item.slot, item.id), () => t('shop.put', { name: name(item.id) }));
  const onTakeOff = (item: ShopItem) => act(() => equip(item.slot, null), () => {
    onSelect(null);
    return t('shop.takenOff', { name: name(item.id) });
  });

  return (
    <section aria-labelledby="office-shop-title" className="flex min-h-0 flex-col gap-3">
      <WalletCard shop={shop} locale={locale} />

      {onArrange && (
        <div className="space-y-1.5">
          <Button variant="line" size="md" className="w-full" onClick={onArrange}>
            <Squares2X2Icon className="h-4 w-4" aria-hidden="true" />{t('shop.arrange')}
          </Button>
          <p className="m-0 text-caption leading-snug text-text-tertiary">{t('shop.arrangeHint')}</p>
        </div>
      )}

      <div className="flex flex-wrap gap-1" role="group" aria-label={t('shop.filter')}>
        {(['all', ...slots] as Filter[]).map(slot => (
          <button
            key={slot}
            type="button"
            aria-pressed={filter === slot}
            onClick={() => setFilter(slot)}
            className={`rounded-full border px-2.5 py-0.5 text-2xs font-medium transition-colors ${filter === slot
              ? 'border-accent-primary bg-accent-primary-subtle text-text-primary'
              : 'border-border-subtle text-text-secondary hover:bg-surface-hover'}`}
          >
            {slot === 'all' ? t('shop.all') : t(`shop.slots.${slot}`)}
          </button>
        ))}
      </div>

      <ul className="m-0 grid list-none grid-cols-2 gap-2 p-0" aria-label={t('shop.title')}>
        {shown.map(item => {
          const state = itemStanding(shop, item);
          const chosen = selected?.id === item.id;
          const picture = pictures[item.id];
          return (
            <li key={item.id}>
              <button
                type="button"
                aria-pressed={chosen}
                onClick={() => onSelect(chosen ? null : item)}
                className={`flex w-full flex-col overflow-hidden rounded-[10px] border text-start transition-colors ${chosen
                  ? 'border-accent-primary ring-1 ring-accent-primary'
                  : 'border-border-subtle hover:border-border-default'} bg-surface-overlay`}
              >
                <span className="relative flex aspect-[4/3] w-full items-center justify-center bg-surface-sunken">
                  {picture
                    ? <img src={picture} alt="" className="h-full w-full object-contain" draggable={false} />
                    : <CubeIcon className="h-7 w-7 text-text-tertiary/60" aria-hidden="true" />}
                  {(state === 'equipped' || state === 'owned') && (
                    <span className={`absolute end-1 top-1 rounded-full px-1.5 py-px text-2xs font-semibold ${state === 'equipped' ? 'bg-[#3fb468] text-white' : 'bg-surface-overlay/90 text-text-secondary'}`}>
                      {t(`shop.state.${state}`)}
                    </span>
                  )}
                </span>
                <span className="flex flex-col gap-0.5 px-2 py-1.5">
                  <span className="truncate text-xs font-medium text-text-primary">{name(item.id)}</span>
                  <span className={`text-2xs tabular-nums ${state === 'short' ? 'text-text-tertiary' : 'text-text-secondary'}`}>
                    {state === 'equipped' || state === 'owned' ? t('shop.yours') : t('shop.price', { price: tokens(item.price) })}
                  </span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>

      {selected && standing && (
        <div className="sticky -bottom-4 -mx-4 -mb-4 space-y-2 border-t border-border-default bg-surface-sunken/95 px-4 py-3 backdrop-blur-sm" aria-live="polite">
          <div className="flex items-baseline justify-between gap-2">
            <p className="m-0 min-w-0 truncate text-sm font-semibold text-text-primary">{name(selected.id)}</p>
            <p className="m-0 shrink-0 text-xs tabular-nums text-text-secondary">{t(`shop.slots.${selected.slot}`)}</p>
          </div>
          {standing === 'equipped' && (
            <Button variant="line" size="md" className="w-full" disabled={busy} onClick={() => void onTakeOff(selected)}>
              {t('shop.takeOff')}
            </Button>
          )}
          {standing === 'owned' && (
            <Button variant="primary" size="md" className="w-full" disabled={busy} onClick={() => void onPut(selected)}>
              {t('shop.putOn')}
            </Button>
          )}
          {standing === 'affordable' && !confirming && (
            <Button variant="primary" size="md" className="w-full" disabled={busy} onClick={() => setConfirming(true)}>
              {t('shop.buy', { price: tokens(selected.price) })}
            </Button>
          )}
          {standing === 'affordable' && confirming && (
            <div className="space-y-2">
              <p className="m-0 text-xs text-text-secondary">
                {t('shop.confirm', { price: tokens(selected.price), after: tokens(shop.wallet.balance - selected.price) })}
              </p>
              <div className="flex gap-2">
                <Button variant="quiet" size="md" className="flex-1" disabled={busy} onClick={() => setConfirming(false)}>
                  {t('shop.cancel')}
                </Button>
                <Button variant="primary" size="md" className="flex-1" disabled={busy} onClick={() => void onBuy(selected)}>
                  {t('shop.confirmBuy')}
                </Button>
              </div>
            </div>
          )}
          {standing === 'short' && (
            <>
              <Button variant="line" size="md" className="w-full" disabled>
                {t('shop.price', { price: tokens(selected.price) })}
              </Button>
              <p className="m-0 text-caption text-text-tertiary">
                {t('shop.short', { missing: tokens(selected.price - shop.wallet.balance) })}
              </p>
            </>
          )}
          {standing !== 'equipped' && <p className="m-0 text-caption text-text-tertiary">{t('shop.previewing')}</p>}
        </div>
      )}
      {message && (
        <p
          role={message.tone === 'error' ? 'alert' : 'status'}
          className={`m-0 flex items-start gap-1.5 text-xs ${message.tone === 'error' ? 'text-status-error' : 'text-text-secondary'}`}
        >
          {message.tone === 'ok' && <CheckCircleIcon className="mt-px h-4 w-4 shrink-0 text-[#3fb468]" aria-hidden="true" />}
          {message.text}
        </p>
      )}
    </section>
  );
}
