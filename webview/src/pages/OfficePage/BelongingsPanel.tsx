import { useMemo } from 'react';
import { ShoppingBagIcon, Squares2X2Icon } from '@heroicons/react/24/outline';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import type { OfficeShop, RoomThing, ShopItem } from './officeTypes';
import { deskCount, shownColor, takeOffKey, type DeskSpot } from './room/deskSpots';
import { colorsOf, inColor } from './room/itemColors';
import type { DeskPlace } from './room/places';
import { ownThings, type PlaceTarget } from './RoomShopPanel';
import { HaveBadge, Picture, Said, Shelf, ShelfBar, Tile, useAsk, usePictures } from './Shelf';
import { ColorPicker, drawableItems, itemStanding, shopColors, wearableItems } from './ShopPanel';
import type { ShopOutcome } from './useOffice';
import { groupClothes } from './wearGroups';

/** What the user's own things are for: to wear, for the desk, or for the office. */
export type OwnArea = 'wear' | 'desk' | 'room';

/** Up to this many clothes stand on one shelf: a heading over each piece would only spread them out. */
const ONE_SHELF = 12;

interface Props {
  shop: OfficeShop | null;
  /** The things of the office; null from a server that keeps none. */
  things: readonly RoomThing[] | null;
  me: string | null;
  connected: boolean;
  night: boolean;
  area: OwnArea;
  onArea: (area: OwnArea) => void;
  equip: (slot: string, item: string | null, place?: DeskPlace | null) => Promise<ShopOutcome>;
  /** Where a thing would go on the user's desk as it stands; null when the desk has no room for it. */
  spotFor: (item: string) => DeskSpot | null;
  /** Starts arranging the user's desk; absent while the office server cannot keep an arrangement. */
  onArrange?: () => void;
  /** Starts standing a thing in the office somewhere, or somewhere else. */
  onPlace: (target: PlaceTarget) => void;
  putAway: (id: number) => Promise<ShopOutcome>;
  /** Opens the shop on the same side. */
  onShop: (area: OwnArea) => void;
}

function Nothing({ text, onShop }: { text: string; onShop: () => void }) {
  const { t } = useTranslation('office');
  return (
    <div className="space-y-2 rounded-[12px] border border-dashed border-border-default p-4 text-center">
      <p className="m-0 text-xs leading-relaxed text-text-secondary">{text}</p>
      <Button size="md" onClick={onShop}><ShoppingBagIcon className="h-4 w-4" aria-hidden="true" />{t('own.toShop')}</Button>
    </div>
  );
}

/**
 * Everything the user has bought, apart from the shop: a click on a piece of clothing puts it on or takes it
 * off, a thing goes on the desk or off it, and a thing for the office is moved or put away. Nothing here costs
 * tokens. Every change is the office server's; this only asks.
 */
export function BelongingsPanel({ shop, things, me, connected, night, area, onArea, equip, spotFor, onArrange, onPlace, putAway, onShop }: Props) {
  const { t } = useTranslation('office');
  const { busy, told, ask } = useAsk();
  const clothes = useMemo(() => (shop ? wearableItems(shop).filter(item => shop.owned.includes(item.id)) : []), [shop]);
  const desk = useMemo(() => (shop ? drawableItems(shop).filter(item => shop.owned.includes(item.id)) : []), [shop]);
  const room = useMemo(() => ownThings(things, me), [things, me]);
  const equipped = shop?.equipped ?? {};
  const pictured = (item: ShopItem) => (shopColors(item).length > 0 ? inColor(item.id, shownColor(item.id, equipped, null)) : item.id);
  const pictures = usePictures(
    area === 'wear' ? clothes.map(item => item.id) : area === 'desk' ? desk.map(pictured) : room.map(thing => thing.item),
    night,
  );
  const name = (id: string) => t(`shop.items.${id}`, { defaultValue: id });

  if (!connected || !shop) {
    return <p className="m-0 text-xs leading-relaxed text-text-secondary">{t(connected ? 'shop.noShop' : 'own.notConnected')}</p>;
  }

  const wearing = clothes.filter(item => itemStanding(shop, item) === 'equipped').length;
  const toggle = (item: ShopItem) => {
    const on = itemStanding(shop, item) === 'equipped';
    void ask(() => equip(item.slot, on ? null : item.id), () => t(on ? 'shop.wear.takenOff' : 'shop.wear.put', { name: name(item.id) }));
  };
  const wardrobe = (items: readonly ShopItem[]) => (
    <ul className="m-0 grid list-none grid-cols-3 gap-1.5 p-0">
      {items.map(item => {
        const on = itemStanding(shop, item) === 'equipped';
        return (
          <li key={item.id}>
            <Tile
              picture={pictures[item.id]}
              name={name(item.id)}
              chosen={on}
              on={on}
              disabled={busy}
              title={t(on ? 'shop.wear.takeOff' : 'shop.wear.putOn')}
              onClick={() => toggle(item)}
              over={on && <HaveBadge on>{t('shop.wear.worn')}</HaveBadge>}
            />
          </li>
        );
      })}
    </ul>
  );

  return (
    <section aria-label={t('tabs.things')} className="flex min-h-0 flex-col gap-3">
      <Tabs
        items={[
          { id: 'wear', label: t('shopTabs.wear') },
          { id: 'desk', label: t('shopTabs.desk') },
          { id: 'room', label: t('shopTabs.room') },
        ]}
        value={area}
        onSelect={onArea}
        label={t('own.areas')}
        look="segmented"
        size="sm"
        fill
      />

      {area === 'wear' && (clothes.length === 0 ? <Nothing text={t('own.noClothes')} onShop={() => onShop('wear')} /> : (
        <>
          <p className="m-0 text-caption leading-snug text-text-tertiary">{t('own.wearHint', { count: wearing })}</p>
          <div className="space-y-4">
            {clothes.length <= ONE_SHELF
              ? wardrobe(groupClothes(clothes).flatMap(({ items }) => items))
              : groupClothes(clothes).map(({ group, items }) => (
                <Shelf key={group} id={`office-own-${group}`} title={t(`shop.groups.${group}`)}>{wardrobe(items)}</Shelf>
              ))}
          </div>
        </>
      ))}

      {area === 'desk' && (
        <>
          {onArrange && (
            <ShelfBar>
              <Button variant="primary" size="md" className="flex-1" onClick={onArrange} title={t('shop.arrangeHint')}>
                <Squares2X2Icon className="h-4 w-4" aria-hidden="true" />{t('shop.arrange')}
              </Button>
            </ShelfBar>
          )}
          {desk.length === 0 ? <Nothing text={t('own.noDesk')} onShop={() => onShop('desk')} /> : (
            <ul className="m-0 list-none space-y-1.5 p-0">
              {desk.map(item => {
                const { owned, onDesk } = deskCount(item.id, shop.owned, shop.copies, shop.equipped);
                const spot = owned > onDesk ? spotFor(item.id) : null;
                const key = takeOffKey(item.id, shop.equipped);
                const shade = shownColor(item.id, shop.equipped, null);
                return (
                  <li key={item.id} className="space-y-2 rounded-[10px] border border-border-subtle bg-surface-overlay p-1.5">
                    <div className="flex items-center gap-2">
                      <span className="flex h-10 w-[52px] shrink-0 items-center justify-center overflow-hidden rounded-[6px] bg-surface-sunken">
                        <Picture url={pictures[pictured(item)]} className="h-5 w-5" />
                      </span>
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="line-clamp-2 text-xs font-medium leading-snug text-text-primary">{name(item.id)}</span>
                        <span className={`text-2xs ${onDesk > 0 ? 'text-[#3fb468]' : 'text-text-tertiary'}`}>
                          {onDesk > 0 ? t('shop.state.equipped') : t('own.offDesk')}{owned > 1 ? ` ${onDesk}/${owned}` : ''}
                        </span>
                      </span>
                      {owned > onDesk && (
                        <Button
                          size="sm"
                          disabled={busy || spot === null}
                          title={spot === null ? t('shop.noRoom') : t('shop.putOn')}
                          aria-label={`${t('shop.putOn')}: ${name(item.id)}`}
                          onClick={() => spot && void ask(
                            () => (spot.place ? equip(spot.slot, inColor(item.id, shade), spot.place) : equip(spot.slot, inColor(item.id, shade))),
                            () => t('shop.put', { name: name(item.id) }),
                          )}
                        >
                          {t('own.put')}
                        </Button>
                      )}
                      {key && (
                        <Button
                          size="sm"
                          variant="quiet"
                          disabled={busy}
                          title={t('shop.takeOff')}
                          aria-label={`${t('shop.takeOff')}: ${name(item.id)}`}
                          onClick={() => void ask(() => equip(key, null), () => t('shop.takenOff', { name: name(item.id) }))}
                        >
                          {t('own.takeOff')}
                        </Button>
                      )}
                    </div>
                    {key && shopColors(item).length > 0 && (
                      <ColorPicker
                        item={item}
                        value={shade ?? colorsOf(item.id)[0]}
                        disabled={busy}
                        onChange={color => {
                          if (shop.equipped[key] !== inColor(item.id, color)) void ask(() => equip(key, inColor(item.id, color)), () => null);
                        }}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </>
      )}

      {area === 'room' && (room.length === 0 ? <Nothing text={t(things === null ? 'roomShop.noRoom' : 'own.noRoom')} onShop={() => onShop('room')} /> : (
        <ul className="m-0 list-none space-y-1.5 p-0">
          {room.map(thing => (
            <li key={thing.id} className="flex items-center gap-2 rounded-[10px] border border-border-subtle bg-surface-overlay p-1.5">
              <span className="flex h-10 w-[52px] shrink-0 items-center justify-center overflow-hidden rounded-[6px] bg-surface-sunken">
                <Picture url={pictures[thing.item]} className="h-5 w-5" />
              </span>
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="line-clamp-2 text-xs font-medium leading-snug text-text-primary">{name(thing.item)}</span>
                <span className="text-2xs text-text-tertiary">{t(thing.place ? 'roomShop.standing' : 'roomShop.away')}</span>
              </span>
              <Button size="sm" disabled={busy} onClick={() => onPlace({ item: thing.item, id: thing.id, place: thing.place })}>
                {t(thing.place ? 'roomShop.move' : 'roomShop.place')}
              </Button>
              {thing.place && (
                <Button variant="quiet" size="sm" disabled={busy} onClick={() => void ask(() => putAway(thing.id), () => t('roomShop.putAway', { name: name(thing.item) }))}>
                  {t('roomShop.putAwayAction')}
                </Button>
              )}
            </li>
          ))}
        </ul>
      ))}

      <Said told={told} />
    </section>
  );
}
