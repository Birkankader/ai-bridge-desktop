import { useMemo, useState } from 'react';
import { ShoppingBagIcon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import { CampaignCards, DiscountBadge, Price } from './Campaigns';
import { formatTokens, type OfficeShop, type RoomThing, type ShopItem } from './officeTypes';
import type { RoomPlace } from './room/lounge';
import { ROOM_SLOTS, roomItemSlot, type RoomSlot } from './room/roomItems';
import { AdminOnlyBadge, WalletCard } from './ShopPanel';
import { Shelf, ShelfBar, Tile, usePictures } from './Shelf';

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
  /** Shows the user's own things for the office, to move or put away. */
  onOwn?: () => void;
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
 * puts away. A thing is placed first and bought when the place is confirmed; what the user bought is
 * among their own things (BelongingsPanel). Every purchase is the office server's; this only asks.
 */
export function RoomShopPanel({ shop, things, me, connected, night, locale, onPlace, onOwn }: Props) {
  const { t } = useTranslation('office');
  const items = useMemo(() => roomShopItems(shop), [shop]);
  const mine = useMemo(() => ownThings(things, me).length, [things, me]);
  const [filter, setFilter] = useState<RoomSlot | 'all'>('all');
  const pictures = usePictures(items.map(item => item.id), night);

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

  const groups = ROOM_SLOTS
    .map(slot => ({ slot, items: items.filter(item => item.slot === slot) }))
    .filter((group): group is { slot: RoomSlot; items: ShopItem[] } => group.items.length > 0);

  return (
    <section aria-labelledby="office-shop-title" className="flex min-h-0 flex-col gap-3">
      <WalletCard shop={shop} locale={locale} />
      <CampaignCards campaigns={shop.campaigns} locale={locale} />
      <ShelfBar>
        <Select
          value={groups.some(group => group.slot === filter) ? filter : 'all'}
          options={[{ value: 'all', label: t('shop.all') }, ...groups.map(group => ({ value: group.slot, label: t(`roomShop.slots.${group.slot}`) }))]}
          onChange={next => setFilter(next as RoomSlot | 'all')}
          ariaLabel={t('shop.filter')}
          className="min-w-0 flex-1"
        />
        {mine > 0 && onOwn && (
          <Button variant="line" size="md" className="shrink-0" onClick={onOwn}>{t('roomShop.own', { count: mine })}</Button>
        )}
      </ShelfBar>
      <p className="m-0 text-caption leading-snug text-text-tertiary">{t('roomShop.hint')}</p>

      <div className="space-y-4">
        {groups.filter(group => filter === 'all' || group.slot === filter || !groups.some(one => one.slot === filter)).map(group => (
          <Shelf key={group.slot} id={`office-room-slot-${group.slot}`} title={t(`roomShop.slots.${group.slot}`)} count={group.items.length}>
            <ul className="m-0 grid list-none grid-cols-2 gap-2 p-0">
              {group.items.map(item => {
                // What costs nothing is to be had with any balance.
                const short = item.price > 0 && shop.wallet.balance < item.price;
                return (
                  <li key={item.id}>
                    <Tile
                      picture={pictures[item.id]}
                      name={name(item.id)}
                      line={<span className={short ? 'text-text-tertiary' : ''}><Price item={item} locale={locale} /></span>}
                      dim={short}
                      disabled={short}
                      title={short ? t('shop.short', { missing: tokens(item.price - shop.wallet.balance) }) : t('roomShop.placeHint')}
                      onClick={() => onPlace({ item: item.id })}
                      over={<>{item.only === 'admin' && <AdminOnlyBadge />}<DiscountBadge item={item} /></>}
                    />
                  </li>
                );
              })}
            </ul>
          </Shelf>
        ))}
      </div>
    </section>
  );
}
