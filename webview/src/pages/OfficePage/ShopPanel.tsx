import { useEffect, useMemo, useState } from 'react';
import { ChevronDownIcon, ShoppingBagIcon, Squares2X2Icon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import { AdminCrown } from './AdminCrown';
import { CampaignCards, DiscountBadge, Price } from './Campaigns';
import { formatTokens, type FairPlay, type OfficeShop, type ShopItem } from './officeTypes';
import { MAX_COPY } from './room/deskKeys';
import { deskCount, shownColor, takeOffKey, type DeskSpot } from './room/deskSpots';
import { coatOf, colorsOf, inColor } from './room/itemColors';
import { DESK_SLOTS, itemSlot, type DeskSlot } from './room/items';
import type { DeskPlace } from './room/places';
import { WEAR_SLOTS, wearSlot } from './room/wear';
import { HaveBadge, Said, Shelf, ShelfBar, Tile, useAsk, usePictures } from './Shelf';
import type { ShopOutcome } from './useOffice';
import { CUTS, groupClothes, inCut, type Cut, type WearGroup } from './wearGroups';

type Filter = DeskSlot | WearGroup | 'all' | 'newyear';

interface Props {
  /** Null while the office server has no shop or has not answered. */
  shop: OfficeShop | null;
  connected: boolean;
  night: boolean;
  locale: string;
  selected: ShopItem | null;
  onSelect: (item: ShopItem | null) => void;
  /** The colour chosen for the chosen item while none of it is on the desk; null is its own look. */
  color?: string | null;
  onColor?: (color: string) => void;
  buy: (item: string, spot?: DeskSpot | null) => Promise<ShopOutcome>;
  equip: (slot: string, item: string | null, place?: DeskPlace | null) => Promise<ShopOutcome>;
  /**
   * Of the chosen desk item, where it would go on the user's desk: its slot, or a copy of it at a free
   * place; null when the desk has no room for it. Absent, it goes into its slot as it always did.
   */
  spot?: DeskSpot | null;
  /** Starts arranging the user's desk; absent while the office server cannot keep an arrangement. */
  onArrange?: () => void;
  /** Things for the desk, or clothes for the figure (`wear`); the desk's by default. */
  area?: 'desk' | 'wear';
}

/** The items of the shop this app can draw on a desk, in the order of the desk's slots. */
export function drawableItems(shop: OfficeShop | null): ShopItem[] {
  if (!shop) return [];
  const known = shop.items.filter(item => item.area === undefined && itemSlot(item.id) === item.slot);
  return DESK_SLOTS.flatMap(slot => known.filter(item => item.slot === slot));
}

/** Whether the shop sells it: a thing the office's admin gave the user is only among their own things. */
function forSale(item: ShopItem): boolean {
  return item.only !== 'given';
}

/** The clothes of the shop this app can draw on a figure, in the order of the figure's slots. */
export function wearableItems(shop: OfficeShop | null): ShopItem[] {
  if (!shop) return [];
  const known = shop.items.filter(item => item.area === 'wear' && wearSlot(item.id) === item.slot);
  return WEAR_SLOTS.flatMap(slot => known.filter(item => item.slot === slot));
}

export type ItemStanding = 'equipped' | 'owned' | 'affordable' | 'short';

/** Whether the user can pay for an item: what costs nothing is to be had with any balance, one in debt too. */
function affordable(shop: OfficeShop, item: ShopItem): boolean {
  return item.price <= 0 || shop.wallet.balance >= item.price;
}

/**
 * What the shop offers for a chosen desk item: taking one off the desk, putting one the user has on it,
 * and buying one (another, where the office server keeps more than one of a kind), each only while the
 * desk has room for it.
 */
export function deskOffer(shop: OfficeShop, item: ShopItem, spot: DeskSpot | null | undefined): {
  takeOff: boolean;
  putOn: boolean;
  buy: 'affordable' | 'short' | null;
  another: boolean;
  room: boolean;
} {
  const { owned, onDesk } = deskCount(item.id, shop.owned, shop.copies, shop.equipped);
  const room = spot !== null;
  const spare = owned > onDesk;
  // One more of what the user has, only from a server that keeps copies, and not while one waits off the desk.
  const buyable = owned === 0 || (shop.copies !== undefined && !spare && owned < MAX_COPY);
  return {
    takeOff: onDesk > 0,
    putOn: spare,
    buy: buyable ? (affordable(shop, item) ? 'affordable' : 'short') : null,
    another: owned > 0,
    room,
  };
}

export function itemStanding(shop: OfficeShop, item: ShopItem): ItemStanding {
  if (shop.equipped[item.slot] === item.id) return 'equipped';
  if (shop.owned.includes(item.id)) return 'owned';
  return affordable(shop, item) ? 'affordable' : 'short';
}

/** How a desk item stands for the user, counting its copies: on the desk, theirs off it, or to buy. */
export function deskStanding(shop: OfficeShop, item: ShopItem): ItemStanding {
  const { owned, onDesk } = deskCount(item.id, shop.owned, shop.copies, shop.equipped);
  if (onDesk > 0) return 'equipped';
  if (owned > 0) return 'owned';
  return affordable(shop, item) ? 'affordable' : 'short';
}

/** The colours of an item that both the office server keeps and this app can draw. */
export function shopColors(item: ShopItem): string[] {
  const drawn = colorsOf(item.id);
  return (item.colors ?? []).filter(color => drawn.includes(color));
}

/** The colours a thing comes in, each a round piece of its cloth, the chosen one ringed. */
export function ColorPicker({ item, value, disabled, onChange }: {
  item: ShopItem;
  value: string;
  disabled: boolean;
  onChange: (color: string) => void;
}) {
  const { t } = useTranslation('office');
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap gap-1.5" role="group" aria-label={t('shop.color')}>
        {shopColors(item).map(color => {
          const { ground, heart, ring } = coatOf(item.id, color);
          return (
            <button
              key={color}
              type="button"
              aria-pressed={color === value}
              aria-label={t(`shop.colors.${color}`)}
              title={t(`shop.colors.${color}`)}
              disabled={disabled}
              onClick={() => onChange(color)}
              className={`h-7 w-7 rounded-full border transition-shadow ${color === value
                ? 'border-surface-base ring-2 ring-accent-primary'
                : 'border-border-subtle hover:ring-1 hover:ring-border-default'}`}
              style={{ background: `radial-gradient(circle, ${heart} 0 26%, ${ring} 28% 46%, ${ground} 48%)` }}
            />
          );
        })}
      </div>
      <p className="m-0 text-caption leading-snug text-text-tertiary">{t('shop.colorHint')}</p>
    </div>
  );
}

/** The mark on a thing the office server sells only to an office admin. */
export function AdminOnlyBadge() {
  const { t } = useTranslation('office');
  return (
    <span className="absolute start-1 top-1 inline-flex items-center gap-0.5 rounded-full bg-[#e9b53a] px-1.5 py-px text-2xs font-semibold text-[#3a2c00]" title={t('shop.adminOnlyHint')}>
      <AdminCrown className="h-3 w-3 shrink-0 text-[#3a2c00]" />{t('shop.adminOnly')}
    </span>
  );
}

/** Which of the things that keep tokens from counting hold now, in the order they are said. */
export function fairPlayNotes(fairPlay: FairPlay): ('frozen' | 'updateNeeded' | 'capReached')[] {
  const notes: ('frozen' | 'updateNeeded' | 'capReached')[] = [];
  if (fairPlay.frozen) notes.push('frozen');
  if (fairPlay.updateNeeded) notes.push('updateNeeded');
  if (fairPlay.dailyCap !== undefined && fairPlay.today >= fairPlay.dailyCap) notes.push('capReached');
  return notes;
}

/**
 * How much of today's tokens the office server counted, of the most it counts in a day, and a
 * sentence for whatever keeps tokens from counting now. Nothing from a server that does not say.
 */
export function FairPlayLine({ fairPlay, locale }: { fairPlay: FairPlay | undefined; locale: string }) {
  const { t } = useTranslation('office');
  if (!fairPlay) return null;
  const tokens = (n: number) => formatTokens(n, locale);
  const cap = fairPlay.dailyCap;
  const notes = fairPlayNotes(fairPlay);
  return (
    <div className="mt-2 space-y-1 border-t border-border-subtle pt-2" data-testid="office-fair-play">
      <p className="m-0 text-caption tabular-nums text-text-secondary">
        {cap !== undefined
          ? t('shop.fair.counted', { today: tokens(fairPlay.today), cap: tokens(cap) })
          : t('shop.fair.countedNoCap', { today: tokens(fairPlay.today) })}
      </p>
      {cap !== undefined && (
        <div className="h-1 overflow-hidden rounded-full bg-surface-sunken" aria-hidden="true">
          <div
            className={`h-full rounded-full ${fairPlay.today >= cap ? 'bg-[#f0b43a]' : 'bg-[#3fb468]'}`}
            style={{ width: `${Math.min(100, Math.round((fairPlay.today / cap) * 100))}%` }}
          />
        </div>
      )}
      {notes.map(note => (
        <p key={note} className="m-0 text-caption leading-snug text-state-warning-fg" data-fair={note}>{t(`shop.fair.${note}`)}</p>
      ))}
    </div>
  );
}

/** The user's tokens to spend, in a row; where they come from and how much of today's counts unfold under it. */
export function WalletCard({ shop, locale }: { shop: OfficeShop; locale: string }) {
  const { t } = useTranslation('office');
  const tokens = (n: number) => formatTokens(n, locale);
  // What keeps tokens from counting now is said without a click.
  const [open, setOpen] = useState(() => shop.fairPlay !== undefined && fairPlayNotes(shop.fairPlay).length > 0);
  return (
    <div className="rounded-[12px] border border-border-subtle bg-surface-overlay shadow-token-sm">
      <h2 id="office-shop-title" className="m-0">
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
          className="flex w-full items-center gap-2 rounded-[12px] px-3 py-2 text-start hover:bg-surface-hover"
          title={t('shop.exact', { tokens: shop.wallet.balance.toLocaleString(locale) })}
        >
          <ShoppingBagIcon className="h-4 w-4 shrink-0 text-text-tertiary" aria-hidden="true" />
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-text-secondary">{t('shop.balance')}</span>
          <span className="text-lg font-semibold tabular-nums text-text-primary">{tokens(shop.wallet.balance)}</span>
          <ChevronDownIcon className={`h-3.5 w-3.5 shrink-0 text-text-tertiary transition-transform ${open ? 'rotate-180' : ''}`} aria-hidden="true" />
        </button>
      </h2>
      {open && (
        <div className="px-3 pb-3">
          <p className="m-0 text-caption text-text-tertiary">
            {shop.wallet.received
              ? t('shop.earnedWithGifts', { earned: tokens(shop.wallet.earned), received: tokens(shop.wallet.received), spent: tokens(shop.wallet.spent) })
              : t('shop.earned', { earned: tokens(shop.wallet.earned), spent: tokens(shop.wallet.spent) })}
          </p>
          <p className="m-0 mt-2 text-caption leading-snug text-text-tertiary">
            {t(shop.fairPlay?.countsUnattended ? 'shop.howUnattendedCounts' : 'shop.how', { days: shop.creditDays ?? 31 })}
          </p>
          <FairPlayLine fairPlay={shop.fairPlay} locale={locale} />
        </div>
      )}
    </div>
  );
}

/**
 * The desk shop, or the clothes shop with `area` `wear`: the user's tokens to spend, the things for
 * sale on shelves of their kind with a picture each, and what a chosen one does: tried on the user's own desk (or figure) in
 * the room, bought after a second click, put on the desk (worn) or taken off. Every purchase is the
 * office server's; this only asks.
 */
export function ShopPanel({ shop, connected, night, locale, selected, onSelect, color = null, onColor, buy, equip, onArrange, area = 'desk', spot }: Props) {
  const { t } = useTranslation('office');
  const wear = area === 'wear';
  // The words of the clothes shop where they differ from the desk's.
  const say = (key: string) => (wear ? `shop.wear.${key}` : `shop.${key}`);
  const [filter, setFilter] = useState<Filter>('all');
  const [cut, setCut] = useState<Cut>('all');
  const [confirming, setConfirming] = useState(false);
  const { busy, told, ask } = useAsk();
  const items = useMemo(() => (wear ? wearableItems(shop) : drawableItems(shop)).filter(forSale), [shop, wear]);
  // A thing in colours is pictured in the one on the desk, or the one being chosen.
  const equipped = shop?.equipped;
  const pictured = (item: ShopItem) => (shopColors(item).length > 0
    ? inColor(item.id, shownColor(item.id, equipped ?? {}, selected?.id === item.id ? color : null))
    : item.id);
  const pictures = usePictures(items.flatMap(item => [item.id, pictured(item)]), night);

  useEffect(() => {
    setConfirming(false);
  }, [selected?.id]);
  // The two halves of the shop have shelves of their own.
  useEffect(() => {
    setFilter('all');
  }, [area]);

  const tokens = (n: number) => formatTokens(n, locale);
  const name = (id: string) => t(`shop.items.${id}`, { defaultValue: id });

  if (!connected || !shop) {
    return (
      <section aria-labelledby="office-shop-title" className="space-y-2">
        <h2 id="office-shop-title" className="m-0 flex items-center gap-2 text-sm font-semibold text-text-primary">
          <ShoppingBagIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />{t(say('title'))}
        </h2>
        <p className="m-0 text-xs leading-relaxed text-text-secondary">{t(connected ? 'shop.noShop' : 'shop.notConnected')}</p>
      </section>
    );
  }

  const offered = wear ? items.filter(item => inCut(item.id, cut)) : items;
  const all: { id: DeskSlot | WearGroup; title: string; items: ShopItem[] }[] = wear
    ? groupClothes(offered).map(({ group, items: hung }) => ({ id: group, title: t(`shop.groups.${group}`), items: hung }))
    : DESK_SLOTS
      .map(slot => ({ id: slot, title: t(`shop.slots.${slot}`), items: offered.filter(item => item.slot === slot) }))
      .filter(shelf => shelf.items.length > 0);
  const seasonal = offered.some(item => item.season === 'newyear');
  const wanted = filter === 'newyear' ? seasonal : all.some(shelf => shelf.id === filter);
  // The men's side has no dresses: a shelf that is gone leaves the whole shop.
  const kind: Filter = wanted ? filter : 'all';
  const shelves = kind === 'all' ? all
    : kind === 'newyear'
      ? all.map(shelf => ({ ...shelf, items: shelf.items.filter(item => item.season === 'newyear') })).filter(shelf => shelf.items.length > 0)
      : all.filter(shelf => shelf.id === kind);
  const kinds = [
    { value: 'all', label: t('shop.all') },
    ...(seasonal ? [{ value: 'newyear', label: t('shop.newYear') }] : []),
    ...all.map(shelf => ({ value: shelf.id, label: shelf.title })),
  ];
  const standing = selected ? itemStanding(shop, selected) : null;
  // A desk item's choices count the ones on the desk and the room left there; clothes stay one of each.
  const offer = selected && !wear ? deskOffer(shop, selected, spot) : null;
  const short = offer ? offer.buy === 'short' : standing === 'short';
  const canBuy = offer ? offer.buy === 'affordable' : standing === 'affordable';
  const blocked = offer ? !offer.room : false;

  const act = (run: () => Promise<ShopOutcome>, done: (outcome: ShopOutcome) => string | null) => ask(run, done).finally(() => setConfirming(false));

  // A desk item bought or put on is let go of: it stands on the desk now, and kept chosen it would try one
  // more of it beside it. Clothes stay chosen, worn.
  const placed = (text: string) => {
    if (!wear) onSelect(null);
    return text;
  };
  // The colour of the chosen item: of the one on the desk, else the one chosen here.
  const shade = selected ? shownColor(selected.id, shop.equipped, color) : null;
  const onBuy = (item: ShopItem) => act(() => (!wear && spot ? buy(inColor(item.id, shade), spot) : buy(inColor(item.id, shade))), () => placed(t(say('bought'), { name: name(item.id) })));
  const onPut = (item: ShopItem) => act(() => (!wear && spot?.place
    ? equip(spot.slot, inColor(item.id, shade), spot.place)
    : equip(!wear && spot ? spot.slot : item.slot, inColor(item.id, shade))), () => placed(t(say('put'), { name: name(item.id) })));
  const onTakeOff = (item: ShopItem) => act(() => equip((wear ? null : takeOffKey(item.id, shop.equipped)) ?? item.slot, null), () => {
    onSelect(null);
    return t(say('takenOff'), { name: name(item.id) });
  });
  // One on the desk changes its colour there and stays chosen, to try the next colour; one that is not
  // yet there is only shown in it.
  const onPaint = (item: ShopItem, next: string) => {
    onColor?.(next);
    const key = takeOffKey(item.id, shop.equipped);
    if (key && shop.equipped[key] !== inColor(item.id, next)) void act(() => equip(key, inColor(item.id, next)), () => null);
  };

  return (
    <section aria-labelledby="office-shop-title" className="flex min-h-0 flex-col gap-3">
      <WalletCard shop={shop} locale={locale} />
      <CampaignCards campaigns={shop.campaigns} locale={locale} />

      <ShelfBar>
        <Select
          value={kind}
          options={kinds}
          onChange={next => setFilter(next as Filter)}
          ariaLabel={t('shop.filter')}
          className="min-w-0 flex-1"
          searchable={false}
        />
        {wear && (
          <Select
            value={cut}
            options={CUTS.map(side => ({ value: side, label: t(`shop.cuts.${side}`) }))}
            onChange={next => setCut(next as Cut)}
            ariaLabel={t('shop.cut')}
            className="w-[104px] shrink-0"
          />
        )}
        {onArrange && !wear && (
          <Button variant="line" size="md" className="shrink-0" onClick={onArrange} title={t('shop.arrangeHint')}>
            <Squares2X2Icon className="h-4 w-4" aria-hidden="true" />{t('shop.arrange')}
          </Button>
        )}
      </ShelfBar>
      {wear && <p className="m-0 text-caption leading-snug text-text-tertiary">{t('shop.wear.hint')}</p>}

      <div className="space-y-4">
        {shelves.map(shelf => (
          <Shelf key={shelf.id} id={`office-shelf-${shelf.id}`} title={shelf.title} count={shelf.items.length}>
            <ul className="m-0 grid list-none grid-cols-2 gap-2 p-0">
              {shelf.items.map(item => {
                const state = wear ? itemStanding(shop, item) : deskStanding(shop, item);
                const count = wear ? 0 : deskCount(item.id, shop.owned, shop.copies, shop.equipped).owned;
                const have = state === 'equipped' || state === 'owned';
                const chosen = selected?.id === item.id;
                return (
                  <li key={item.id}>
                    <Tile
                      picture={pictures[pictured(item)] ?? pictures[item.id]}
                      name={name(item.id)}
                      line={have ? t('shop.yours') : <span className={state === 'short' ? 'text-text-tertiary' : ''}><Price item={item} locale={locale} /></span>}
                      chosen={chosen}
                      on={state === 'equipped'}
                      dim={state === 'short' && !chosen}
                      onClick={() => onSelect(chosen ? null : item)}
                      over={(
                        <>
                          {item.only === 'admin' && <AdminOnlyBadge />}
                          {!have && <DiscountBadge item={item} />}
                          {have && (
                            <HaveBadge on={state === 'equipped'}>
                              {t(wear && state === 'equipped' ? 'shop.wear.worn' : `shop.state.${state}`)}{count > 1 ? ` ×${count}` : ''}
                            </HaveBadge>
                          )}
                        </>
                      )}
                    />
                  </li>
                );
              })}
            </ul>
          </Shelf>
        ))}
      </div>

      <Said told={told} />
      {selected && standing && (
        <div className="sticky -bottom-4 z-10 -mx-4 -mb-4 space-y-2 border-t border-border-default bg-surface-sunken/95 px-4 py-3 backdrop-blur-sm" aria-live="polite">
          <div className="flex items-baseline justify-between gap-2">
            <p className="m-0 min-w-0 truncate text-sm font-semibold text-text-primary">{name(selected.id)}</p>
            <p className="m-0 shrink-0 text-xs tabular-nums text-text-secondary">{canBuy || short ? <Price item={selected} locale={locale} /> : t('shop.yours')}</p>
          </div>
          {shopColors(selected).length > 0 && (
            <ColorPicker item={selected} value={shade ?? colorsOf(selected.id)[0]} disabled={busy} onChange={next => onPaint(selected, next)} />
          )}
          {(offer ? offer.takeOff : standing === 'equipped') && (
            <Button variant="line" size="md" className="w-full" disabled={busy} onClick={() => void onTakeOff(selected)}>
              {t(say('takeOff'))}
            </Button>
          )}
          {(offer ? offer.putOn : standing === 'owned') && (
            <Button variant="primary" size="md" className="w-full" disabled={busy || blocked} onClick={() => void onPut(selected)}>
              {t(say('putOn'))}
            </Button>
          )}
          {canBuy && selected.price <= 0 && (
            // Nothing leaves the wallet, so there is nothing to confirm.
            <Button variant="primary" size="md" className="w-full" disabled={busy || blocked} onClick={() => void onBuy(selected)}>
              {t(offer?.another ? 'shop.buyAnotherFree' : 'shop.buyFree')}
            </Button>
          )}
          {canBuy && selected.price > 0 && (!confirming || blocked) && (
            <Button variant="primary" size="md" className="w-full" disabled={busy || blocked} onClick={() => setConfirming(true)}>
              {t(offer?.another ? 'shop.buyAnother' : 'shop.buy', { price: tokens(selected.price) })}
            </Button>
          )}
          {canBuy && selected.price > 0 && confirming && !blocked && (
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
          {short && (
            <>
              <Button variant="line" size="md" className="w-full" disabled>
                {t('shop.price', { price: tokens(selected.price) })}
              </Button>
              <p className="m-0 text-caption text-text-tertiary">
                {t('shop.short', { missing: tokens(selected.price - shop.wallet.balance) })}
              </p>
            </>
          )}
          {selected.only === 'admin' && (
            <p className="m-0 flex items-center gap-1 text-caption text-text-secondary"><AdminCrown />{t('shop.adminOnlyHint')}</p>
          )}
          {blocked && (offer?.putOn || offer?.buy) && (
            <p className="m-0 text-caption leading-snug text-state-warning-fg" data-office-no-room>{t('shop.noRoom')}</p>
          )}
          {!blocked && (offer ? offer.buy !== null || offer.putOn : standing !== 'equipped') && (
            <p className="m-0 text-caption text-text-tertiary">{t(say('previewing'))}</p>
          )}
        </div>
      )}
    </section>
  );
}
