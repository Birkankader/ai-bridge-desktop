import { ArrowsPointingOutIcon, ArchiveBoxArrowDownIcon, BeakerIcon, CakeIcon, EyeIcon, SparklesIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useTranslation } from '@/i18n';
import { formatTokens, giftBlock, type OfficePerson, type RoomThing, type ShopItem } from './officeTypes';
import type { ActKind } from './room/acts';
import type { OfficeGift } from './room/gifts';
import type { RoomPick } from './room/OfficeScene';

/** What a click on a person offers: the gifts the shop sells and what stands in the way of each. */
export interface GiftMenu {
  /** The gifts for sale, in the order to list them. */
  items: ShopItem[];
  /** The user's tokens to spend. */
  balance: number;
  /** The gifts under way, to see who has one from the user already and whose desk is full. */
  gifts: readonly OfficeGift[];
  /** Now, on the office server's clock, in milliseconds. */
  now: number;
  locale: string;
  onSend: (person: OfficePerson, item: string) => void;
}

interface Props {
  pick: RoomPick;
  /** The user's own person id, if they are in the room. */
  me: string | null;
  /** The display name of a thing's buyer, if they are known here. */
  ownerName: string | null;
  /** Why the user cannot do anything in the room now, or null when they can. */
  blocked: string | null;
  onAct: (kind: ActKind, target: string) => void;
  onMove: (thing: RoomThing) => void;
  onPutAway: (thing: RoomThing) => void;
  /** The gifts one can send a person; null from a server without gifts. */
  gifts?: GiftMenu | null;
  onClose: () => void;
}

const ACT_ICON: Record<ActKind, JSX.Element> = {
  watch: <EyeIcon className="h-4 w-4" />,
  drink: <BeakerIcon className="h-4 w-4" />,
  water: <SparklesIcon className="h-4 w-4" />,
};

/**
 * The entries for a click on a person: a gift to send them, drinks then something to eat, each with its
 * price and, when it cannot be sent, why. None for the user's own figure or a server without gifts.
 */
function giftEntries(
  person: OfficePerson,
  me: string | null,
  blocked: string | null,
  gifts: GiftMenu | null | undefined,
  t: (key: string, options?: Record<string, unknown>) => string,
): RailMenuEntry[] {
  if (!gifts || gifts.items.length === 0 || person.id === me) return [];
  const block = giftBlock(me, person, gifts.gifts, gifts.now);
  const why = blocked
    ?? (block === 'notHere' ? t('gifts.notHere', { name: person.name })
      : block === 'pending' ? t('gifts.pending', { name: person.name })
        : block === 'full' ? t('gifts.full', { name: person.name })
          : null);
  const entries: RailMenuEntry[] = [{ id: 'gifts', caption: t('gifts.menuCaption', { name: person.name }) }];
  let food = false;
  for (const item of gifts.items) {
    if (item.slot !== 'drink' && !food) {
      food = true;
      entries.push({ id: 'gifts.food', separator: true });
    }
    const gift = t(`shop.items.${item.id}`, { defaultValue: item.id });
    const short = gifts.balance < item.price;
    entries.push({
      id: `gift.${item.id}`,
      label: t('gifts.send', { gift }),
      icon: item.slot === 'drink' ? <BeakerIcon className="h-4 w-4" /> : <CakeIcon className="h-4 w-4" />,
      meta: formatTokens(item.price, gifts.locale),
      disabled: why !== null || short,
      title: why ?? (short ? t('gifts.notEnough', { price: formatTokens(item.price, gifts.locale) }) : undefined),
      onSelect: () => gifts.onSend(person, item.id),
    });
  }
  return entries;
}

/** The entries of the menu of a click in the room, as plain data: what was clicked and what can be done. */
export function roomMenuEntries(
  pick: RoomPick,
  me: string | null,
  ownerName: string | null,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
  actions: Pick<Props, 'onAct' | 'onMove' | 'onPutAway'>,
  gifts?: GiftMenu | null,
): RailMenuEntry[] {
  if (pick.person) return giftEntries(pick.person, me, blocked, gifts, t);
  const entries: RailMenuEntry[] = [];
  const thing = pick.thing;
  if (thing) {
    const name = t(`shop.items.${thing.item}`, { defaultValue: thing.item });
    const mine = me !== null && thing.owner === me;
    entries.push({
      id: 'thing',
      caption: mine ? t('menu.yours', { name }) : ownerName ? t('menu.whose', { name, owner: ownerName }) : name,
    });
  }
  const act = pick.act;
  if (act) {
    entries.push({
      id: `act.${act}`,
      label: t(`acts.${act}`),
      icon: ACT_ICON[act],
      disabled: blocked !== null,
      title: blocked ?? undefined,
      onSelect: () => actions.onAct(act, pick.target),
    });
  }
  if (thing && me !== null && thing.owner === me) {
    entries.push({
      id: 'move',
      label: t('roomShop.move'),
      icon: <ArrowsPointingOutIcon className="h-4 w-4" />,
      onSelect: () => actions.onMove(thing),
    });
    entries.push({
      id: 'putAway',
      label: t('roomShop.putAwayAction'),
      icon: <ArchiveBoxArrowDownIcon className="h-4 w-4" />,
      onSelect: () => actions.onPutAway(thing),
    });
  }
  return entries;
}

/**
 * The small menu at a click in the room: watch outside, drink water, water a plant, move one's own
 * thing, or send someone a gift.
 */
export function RoomMenu({ pick, me, ownerName, blocked, onAct, onMove, onPutAway, gifts = null, onClose }: Props) {
  const { t } = useTranslation('office');
  const items = roomMenuEntries(pick, me, ownerName, blocked, t, { onAct, onMove, onPutAway }, gifts);
  if (items.length === 0) return null;
  const label = pick.person ? t('gifts.menuLabel', { name: pick.person.name }) : t('menu.label');
  return <RailMenu x={pick.x} y={pick.y} label={label} items={items} onClose={onClose} />;
}
