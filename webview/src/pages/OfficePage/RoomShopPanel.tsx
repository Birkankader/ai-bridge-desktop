import { useEffect, useMemo, useState } from 'react';
import { CheckCircleIcon, CubeIcon, ShoppingBagIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { CampaignCards, DiscountBadge, Price } from './Campaigns';
import { formatTokens, type OfficeShop, type RoomThing, type ShopItem } from './officeTypes';
import type { RoomPlace } from './room/lounge';
import { ROOM_SLOTS, roomItemSlot, type RoomSlot } from './room/roomItems';
import { drawThumbnails, keptThumbnail } from './room/thumbnails';
import { AdminOnlyBadge, WalletCard } from './ShopPanel';
import type { ShopOutcome } from './useOffice';

/** What to stand in the lounge: a thing to buy, or one of the user's own to move. */
export interface PlaceTarget {
  item: string;
  /** The thing's own id when it was bought already. */
  id?: number;
  /** Where it stands now, if anywhere. */
  place?: RoomPlace | null;
}

interface Props {
  /** Null while the office server has no shop or has not answered. */
  shop: OfficeShop | null;
  /** The things of the office; null from a server that keeps none. */
  things: readonly RoomThing[] | null;
  /** The user's own person id, if they are in the room. */
  me: string | null;
  connected: boolean;
  night: boolean;
  locale: string;
  /** Starts placing a thing in the lounge. */
  onPlace: (target: PlaceTarget) => void;
  /** Puts one of the user's things away. */
  putAway: (id: number) => Promise<ShopOutcome>;
}

/** The office's things for sale this app can draw, in the order of the lounge's groups. */
export function roomShopItems(shop: OfficeShop | null): ShopItem[] {
  if (!shop) return [];
  const known = shop.items.filter(item => item.area === 'room' && roomItemSlot(item.id) === item.slot);
  return ROOM_SLOTS.flatMap(slot => known.filter(item => item.slot === slot));
}

/** The user's own things for the office this app can draw: standing ones first, then the ones put away. */
export function ownThings(things: readonly RoomThing[] | null, me: string | null): RoomThing[] {
  if (!things || !me) return [];
  const own = things.filter(thing => thing.owner === me && roomItemSlot(thing.item) !== null);
  return [...own.filter(thing => thing.place), ...own.filter(thing => !thing.place)];
}

/**
 * The office shop: things for the lounge beside the desks, which everyone sees and only their buyer
 * moves. A thing is placed first and bought when the place is confirmed; the user's own things are
 * listed to move, put away or place again. Every purchase is the office server's; this only asks.
 */
export function RoomShopPanel({ shop, things, me, connected, night, locale, onPlace, putAway }: Props) {
  const { t } = useTranslation('office');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ tone: 'ok' | 'error'; text: string } | null>(null);
  const items = useMemo(() => roomShopItems(shop), [shop]);
  const mine = useMemo(() => ownThings(things, me), [things, me]);
  const ids = useMemo(() => [...new Set([...items.map(item => item.id), ...mine.map(thing => thing.item)])], [items, mine]);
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

  if (things === null) {
    return (
      <section aria-labelledby="office-shop-title" className="flex min-h-0 flex-col gap-3">
        <WalletCard shop={shop} locale={locale} />
        <p className="m-0 text-xs leading-relaxed text-text-secondary">{t('roomShop.noRoom')}</p>
      </section>
    );
  }

  const onPutAway = async (thing: RoomThing) => {
    setBusy(true);
    setMessage(null);
    try {
      const outcome = await putAway(thing.id);
      if (outcome.refused) {
        setMessage({ tone: 'error', text: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }) });
      } else {
        setMessage({ tone: 'ok', text: t('roomShop.putAway', { name: name(thing.item) }) });
      }
    } catch (error) {
      setMessage({ tone: 'error', text: error instanceof Error ? error.message : String(error) });
    } finally {
      setBusy(false);
    }
  };

  const groups = ROOM_SLOTS
    .map(slot => ({ slot, items: items.filter(item => item.slot === slot) }))
    .filter((group): group is { slot: RoomSlot; items: ShopItem[] } => group.items.length > 0);

  return (
    <section aria-labelledby="office-shop-title" className="flex min-h-0 flex-col gap-3">
      <WalletCard shop={shop} locale={locale} />
      <CampaignCards campaigns={shop.campaigns} locale={locale} />
      <p className="m-0 text-caption leading-snug text-text-tertiary">{t('roomShop.hint')}</p>

      {mine.length > 0 && (
        <section aria-labelledby="office-own-things" className="space-y-1.5">
          <h3 id="office-own-things" className="m-0 text-xs font-medium text-text-secondary">{t('roomShop.yours')}</h3>
          <ul className="m-0 list-none space-y-1 p-0">
            {mine.map(thing => (
              <li key={thing.id} className="flex items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-overlay p-1.5">
                <span className="flex h-9 w-12 shrink-0 items-center justify-center overflow-hidden rounded-[6px] bg-surface-sunken">
                  {pictures[thing.item]
                    ? <img src={pictures[thing.item]} alt="" className="h-full w-full object-contain" draggable={false} />
                    : <CubeIcon className="h-5 w-5 text-text-tertiary/60" aria-hidden="true" />}
                </span>
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="truncate text-xs font-medium text-text-primary">{name(thing.item)}</span>
                  <span className="text-2xs text-text-tertiary">{t(thing.place ? 'roomShop.standing' : 'roomShop.away')}</span>
                </span>
                {thing.place ? (
                  <>
                    <Button variant="line" size="sm" disabled={busy} onClick={() => onPlace({ item: thing.item, id: thing.id, place: thing.place })}>
                      {t('roomShop.move')}
                    </Button>
                    <Button variant="quiet" size="sm" disabled={busy} onClick={() => void onPutAway(thing)}>
                      {t('roomShop.putAwayAction')}
                    </Button>
                  </>
                ) : (
                  <Button variant="line" size="sm" disabled={busy} onClick={() => onPlace({ item: thing.item, id: thing.id, place: null })}>
                    {t('roomShop.place')}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {groups.map(group => (
        <section key={group.slot} aria-labelledby={`office-room-slot-${group.slot}`} className="space-y-1.5">
          <h3 id={`office-room-slot-${group.slot}`} className="m-0 text-xs font-medium text-text-secondary">{t(`roomShop.slots.${group.slot}`)}</h3>
          <ul className="m-0 grid list-none grid-cols-2 gap-2 p-0">
            {group.items.map(item => {
              // What costs nothing is to be had with any balance.
              const short = item.price > 0 && shop.wallet.balance < item.price;
              const picture = pictures[item.id];
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    disabled={short}
                    title={short ? t('shop.short', { missing: tokens(item.price - shop.wallet.balance) }) : t('roomShop.placeHint')}
                    onClick={() => onPlace({ item: item.id })}
                    className="flex w-full flex-col overflow-hidden rounded-[10px] border border-border-subtle bg-surface-overlay text-start transition-colors hover:border-border-default disabled:cursor-not-allowed disabled:opacity-60 disabled:hover:border-border-subtle"
                  >
                    <span className="relative flex aspect-[4/3] w-full items-center justify-center bg-surface-sunken">
                      {picture
                        ? <img src={picture} alt="" className="h-full w-full object-contain" draggable={false} />
                        : <CubeIcon className="h-7 w-7 text-text-tertiary/60" aria-hidden="true" />}
                      {item.only === 'admin' && <AdminOnlyBadge />}
                      <DiscountBadge item={item} />
                    </span>
                    <span className="flex flex-col gap-0.5 px-2 py-1.5">
                      <span className="truncate text-xs font-medium text-text-primary">{name(item.id)}</span>
                      <span className={`text-2xs tabular-nums ${short ? 'text-text-tertiary' : 'text-text-secondary'}`}>
                        <Price item={item} locale={locale} />
                      </span>
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      ))}

      {message && (
        <p
          role={message.tone === 'error' ? 'alert' : 'status'}
          className={`m-0 flex items-start gap-1.5 text-xs ${message.tone === 'error' ? 'text-state-error-fg' : 'text-text-secondary'}`}
        >
          {message.tone === 'ok' && <CheckCircleIcon className="mt-px h-4 w-4 shrink-0 text-[#3fb468]" aria-hidden="true" />}
          {message.text}
        </p>
      )}
    </section>
  );
}
