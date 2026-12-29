import {
  ArchiveBoxArrowDownIcon, ArrowsPointingOutIcon, BeakerIcon, CakeIcon, CircleStackIcon, CursorArrowRaysIcon, EyeIcon,
  HandRaisedIcon, MusicalNoteIcon, PencilSquareIcon, SparklesIcon, Squares2X2Icon, TrophyIcon,
} from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useTranslation } from '@/i18n';
import { discountOf, formatTokens, giftBlock, type OfficePerson, type RoomThing, type ShopItem } from './officeTypes';
import { FOOSBALL_ITEM, type FoosballMatch, type InviteBlock } from './foosball/foosball';
import type { ActKind } from './room/acts';
import { bowlOf, type BowlId } from './room/bowls';
import type { OfficeGift } from './room/gifts';
import { splitColor } from './room/itemColors';
import type { RoomPick } from './room/OfficeScene';
import { MOST_BALLS, SNOW_PARTS, type SnowPart, type Snowman } from './room/snowman';
import { ruleOf } from './room/uses';
import { WHITEBOARD, type BoardSide } from './room/whiteboard';
import { wordsFor } from './WalkBar';

/** What a click on a person offers: the gifts the shop sells and what stands in the way of each. */
export interface GiftMenu {
  /** The gifts for sale, in the order to list them. */
  items: ShopItem[];
  /** The user's tokens to spend. */
  balance: number;
  /** Whether half of a gift's price goes to the one it is for, as the office server does since it says how much came with gifts. */
  shares?: boolean;
  /** The gifts under way, to see who has one from the user already and whose desk is full. */
  gifts: readonly OfficeGift[];
  /** Now, on the office server's clock, in milliseconds. */
  now: number;
  locale: string;
  onSend: (person: OfficePerson, item: string) => void;
}

/** What a click on the office's music box offers. */
export interface MusicMenu {
  /** The song that plays now, if one does. */
  playing: string | null;
  /** The user's own coins, and the tokens for one more. */
  coins: number;
  coinPrice: number;
  /** The user's tokens to spend. */
  balance: number;
  locale: string;
  /** Opens the box's list of songs. */
  onChoose: () => void;
  onBuyCoin: () => void;
}

/** What a click on a foosball table, or on someone who could play, offers. */
export interface FoosballMenu {
  /** The match on the table clicked, and the names of its two sides. */
  match: FoosballMatch | null;
  names: [string, string];
  /** The match is the user's own, and can be taken up in this window. */
  mine: boolean;
  coins: number;
  /** A table stands in the office to call someone to. */
  hasTable: boolean;
  /** Why the person clicked cannot play now, or null when they can. */
  personBlock: InviteBlock | null;
  /** Opens the table's dialog; from a person, with them first in it. */
  onPlay: () => void;
  onResume: () => void;
}

/** What a click on a thing offers by walking up to it, and what can be done with a whiteboard from here. */
export interface WalkMenu {
  /** Why the user cannot walk about now, or null when they can. */
  blocked: string | null;
  /** Whether everyone may carry the office's things, not only who bought them. */
  carryAll: boolean;
  /** Gets up, goes to the target and uses it, or takes it up. */
  onUse: (target: string) => void;
  onCarry: (target: string) => void;
  /** Whether a whiteboard can be written on, and opening the one with that id at the face clicked. */
  board?: boolean;
  onBoard?: (id: number, side: BoardSide) => void;
}

/** What a click on a thing on the user's own desk offers. */
export interface DeskMenu {
  /** Per slot, what the office server has on the user's desk: a thing only tried there is not theirs to take off. */
  equipped: Readonly<Record<string, string>>;
  onTakeOff: (slot: string, item: string) => void;
  /** Starts arranging the desk, with this thing chosen; absent while it cannot be arranged. */
  onArrange?: (slot: string) => void;
}

/** The cats' bowls, for a click on one: how full it is now (0 to 1) and the name of who filled it last. */
export interface BowlsMenu {
  levelOf: (id: BowlId) => number;
  filledBy: (id: BowlId) => string | null;
  locale: string;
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
  /** The office's music box; null for an office without one. */
  music?: MusicMenu | null;
  /** The office's foosball; null for an office without it. */
  foosball?: FoosballMenu | null;
  /** Walking up to things to use and carry them. */
  walk?: WalkMenu | null;
  /** Taking things off the user's own desk; null while there is no shop. */
  desk?: DeskMenu | null;
  /** The cats' bowls; null in an office without them. */
  bowls?: BowlsMenu | null;
  /** Puts a part on a snowman or takes it off; without it a snowman's parts cannot be changed. */
  onDecorate?: (snowman: Snowman, part: SnowPart, on: boolean) => void;
  onClose: () => void;
}

/** A bowl this full is not filled again. */
const FULL_ENOUGH = 0.95;

/** The entries for a click on a bowl of the cats: how full it is, who filled it last, and filling it. */
function bowlEntries(id: BowlId, bowls: BowlsMenu, target: string, blocked: string | null, t: (key: string, options?: Record<string, unknown>) => string, onAct: Props['onAct']): RailMenuEntry[] {
  const level = bowls.levelOf(id);
  const by = bowls.filledBy(id);
  const enough = level > FULL_ENOUGH;
  // Never "0% full" while there is something in it.
  const percent = new Intl.NumberFormat(bowls.locale, { style: 'percent' }).format(Math.max(0.01, level));
  const said = [t(`cats.${id}`), level > 0 ? t('cats.full', { percent }) : t('cats.empty'), ...(by !== null ? [t('cats.by', { name: by })] : [])];
  return [
    { id: 'bowl', caption: said.join(' · ') },
    {
      id: 'act.fill',
      label: t(id === 'food' ? 'acts.fillFood' : 'acts.fillWater'),
      icon: ACT_ICON.fill,
      disabled: blocked !== null || enough,
      title: blocked ?? (enough ? t('cats.enough') : undefined),
      onSelect: () => onAct('fill', target),
    },
  ];
}

const ACT_ICON: Record<ActKind, JSX.Element> = {
  watch: <EyeIcon className="h-4 w-4" />,
  drink: <BeakerIcon className="h-4 w-4" />,
  water: <SparklesIcon className="h-4 w-4" />,
  fill: <SparklesIcon className="h-4 w-4" />,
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
  const entries: RailMenuEntry[] = [{ id: 'gifts', caption: t(gifts.shares ? 'gifts.menuCaptionShare' : 'gifts.menuCaption', { name: person.name }) }];
  let food = false;
  for (const item of gifts.items) {
    if (item.slot !== 'drink' && !food) {
      food = true;
      entries.push({ id: 'gifts.food', separator: true });
    }
    const gift = t(`shop.items.${item.id}`, { defaultValue: item.id });
    const short = gifts.balance < item.price;
    const off = discountOf(item);
    entries.push({
      id: `gift.${item.id}`,
      label: t('gifts.send', { gift }),
      icon: item.slot === 'drink' ? <BeakerIcon className="h-4 w-4" /> : <CakeIcon className="h-4 w-4" />,
      // A menu's price is plain words: how much a campaign takes off stands before it.
      meta: off === null ? formatTokens(item.price, gifts.locale) : `${t('campaign.off', { percent: off })} · ${formatTokens(item.price, gifts.locale)}`,
      disabled: why !== null || short,
      title: why ?? (short ? t('gifts.notEnough', { price: formatTokens(item.price, gifts.locale) }) : undefined),
      onSelect: () => gifts.onSend(person, item.id),
    });
  }
  return entries;
}

/**
 * The entries for a snowman clicked or held: who rolled it, its eyes, nose, scarf and hat to put on or
 * take off, and while it is not three balls tall how to make it taller.
 */
function snowmanEntries(
  snowman: Snowman,
  me: string | null,
  byName: string | null,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
  onDecorate: Props['onDecorate'],
): RailMenuEntry[] {
  const what = t(snowman.balls.length > 1 ? 'snow.snowman' : 'snow.ball');
  const caption = me !== null && snowman.by === me ? t('snow.yours', { what }) : byName ? t('snow.by', { what, name: byName }) : what;
  const entries: RailMenuEntry[] = [{ id: 'snowman', caption }];
  for (const part of SNOW_PARTS) {
    const on = snowman.parts.includes(part);
    entries.push({
      id: `snow.${part}`,
      label: t(`snow.parts.${part}`),
      checked: on,
      disabled: blocked !== null || !onDecorate,
      title: blocked ?? undefined,
      onSelect: () => onDecorate?.(snowman, part, !on),
    });
  }
  if (snowman.balls.length < MOST_BALLS) entries.push({ id: 'snow.stack', caption: t('snow.stackHint') });
  return entries;
}

/** The entries for a click on the music box: what plays or how many coins one has, its songs, and a coin to buy. */
function musicEntries(
  music: MusicMenu | null | undefined,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
): RailMenuEntry[] {
  if (!music) return [];
  const price = formatTokens(music.coinPrice, music.locale);
  const poor = music.balance < music.coinPrice;
  return [
    { id: 'music', caption: music.playing ? t('music.playingNow', { title: music.playing }) : t('music.box') },
    {
      id: 'music.play',
      label: t('music.play'),
      icon: <MusicalNoteIcon className="h-4 w-4" />,
      meta: t('music.coins', { count: music.coins }),
      disabled: blocked !== null,
      title: blocked ?? undefined,
      onSelect: music.onChoose,
    },
    {
      id: 'music.coin',
      label: t('music.buyCoin'),
      icon: <CircleStackIcon className="h-4 w-4" />,
      meta: price,
      disabled: blocked !== null || poor,
      title: blocked ?? (poor ? t('music.notEnough', { price }) : undefined),
      onSelect: music.onBuyCoin,
    },
  ];
}

/** The entries for a foosball table: who plays on it now, or a game to start. */
function tableEntries(
  foosball: FoosballMenu | null | undefined,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
): RailMenuEntry[] {
  if (!foosball) return [];
  const { match, names, mine, coins } = foosball;
  const icon = <TrophyIcon className="h-4 w-4" />;
  if (!match) {
    return [{
      id: 'foosball.play',
      label: t('foosball.play'),
      icon,
      meta: t('music.coins', { count: coins }),
      disabled: blocked !== null,
      title: blocked ?? undefined,
      onSelect: foosball.onPlay,
    }];
  }
  const [a, b] = names;
  const entries: RailMenuEntry[] = [{
    id: 'foosball.match',
    caption: match.stage === 'playing' ? t('foosball.live', { a, b, x: match.score[0], y: match.score[1] }) : t('foosball.calling', { a, b }),
  }];
  if (mine && match.stage === 'playing') entries.push({ id: 'foosball.resume', label: t('foosball.resume'), icon, onSelect: foosball.onResume });
  return entries;
}

/** The entry for a colleague clicked: a call to the foosball table, while one stands in the office. */
function callEntries(
  person: OfficePerson,
  me: string | null,
  blocked: string | null,
  foosball: FoosballMenu | null | undefined,
  t: (key: string, options?: Record<string, unknown>) => string,
): RailMenuEntry[] {
  if (!foosball?.hasTable || person.id === me) return [];
  const why = blocked ?? (foosball.personBlock ? t(`foosball.block.${foosball.personBlock}`, { name: person.name }) : null);
  return [{
    id: 'foosball.call',
    label: t('foosball.call'),
    icon: <TrophyIcon className="h-4 w-4" />,
    disabled: why !== null,
    title: why ?? undefined,
    onSelect: foosball.onPlay,
  }];
}

/**
 * What one does with a thing by walking up to it: sit down, play, warm up, read, and carry it to another
 * place. What a figure does there without getting up for a walk (`act`) is not said twice.
 */
function walkEntries(pick: RoomPick, me: string | null, walk: WalkMenu, t: (key: string, options?: Record<string, unknown>) => string): RailMenuEntry[] {
  const { thing, target } = pick;
  const rule = ruleOf(target, thing?.item);
  const off = thing?.off === true;
  const entries: RailMenuEntry[] = [];
  const add = (id: string, label: string, icon: JSX.Element, onSelect: () => void) => entries.push({
    id, label, icon, disabled: walk.blocked !== null, title: walk.blocked ?? undefined, onSelect,
  });
  // A whiteboard is opened from here, without getting up.
  if (rule?.kind && !pick.act && !(walk.board && thing?.item === WHITEBOARD)) {
    // A fire that is out is lit first.
    const kind = off ? 'switch' : rule.kind;
    add(`use.${kind}`, wordsFor(kind, null, off, t), <CursorArrowRaysIcon className="h-4 w-4" />, () => walk.onUse(target));
  }
  if (mayMove(thing, me, walk)) {
    add('carry', t('walk.carryByHand'), <HandRaisedIcon className="h-4 w-4" />, () => walk.onCarry(target));
  }
  return entries;
}

/** Whether the user may stand `thing` somewhere else: their own, and anyone's while everyone may carry. */
function mayMove(thing: RoomThing | null | undefined, me: string | null, walk: WalkMenu | null | undefined): boolean {
  if (!thing) return false;
  return (me !== null && thing.owner === me) || (walk?.carryAll === true && thing.place !== null);
}

/** The entries for a thing on the user's own desk: what it is, taking it off, and arranging the desk. */
function deskEntries(
  { slot, item }: { slot: string; item: string },
  blocked: string | null,
  desk: DeskMenu | null | undefined,
  t: (key: string, options?: Record<string, unknown>) => string,
): RailMenuEntry[] {
  if (!desk || desk.equipped[slot] !== item) return [];
  const id = splitColor(item).item;
  return [
    { id: 'desk', caption: t('menu.yours', { name: t(`shop.items.${id}`, { defaultValue: id }) }) },
    {
      id: 'desk.takeOff',
      label: t('shop.takeOff'),
      icon: <ArchiveBoxArrowDownIcon className="h-4 w-4" />,
      disabled: blocked !== null,
      title: blocked ?? undefined,
      onSelect: () => desk.onTakeOff(slot, item),
    },
    ...(desk.onArrange ? [{
      id: 'desk.arrange',
      label: t('shop.arrange'),
      icon: <Squares2X2Icon className="h-4 w-4" />,
      disabled: blocked !== null,
      title: blocked ?? undefined,
      onSelect: () => desk.onArrange?.(slot),
    }] : []),
  ];
}

/** The entries of the menu of a click in the room, as plain data: what was clicked and what can be done. */
export function roomMenuEntries(
  pick: RoomPick,
  me: string | null,
  ownerName: string | null,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
  actions: Pick<Props, 'onAct' | 'onMove' | 'onPutAway' | 'onDecorate'>,
  gifts?: GiftMenu | null,
  music?: MusicMenu | null,
  foosball?: FoosballMenu | null,
  walk?: WalkMenu | null,
  desk?: DeskMenu | null,
  bowls?: BowlsMenu | null,
): RailMenuEntry[] {
  const bowl = bowlOf(pick.target);
  if (bowl) return bowls ? bowlEntries(bowl, bowls, pick.target, blocked, t, actions.onAct) : [];
  if (pick.desk) return deskEntries(pick.desk, blocked, desk, t);
  if (pick.target === 'jukebox') return musicEntries(music, blocked, t);
  if (pick.person) {
    const call = callEntries(pick.person, me, blocked, foosball, t);
    const sending = giftEntries(pick.person, me, blocked, gifts, t);
    return call.length > 0 && sending.length > 0 ? [...call, { id: 'foosball.gifts', separator: true }, ...sending] : [...call, ...sending];
  }
  if (pick.snowman) return snowmanEntries(pick.snowman, me, ownerName, blocked, t, actions.onDecorate);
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
  if (thing?.item === WHITEBOARD && walk?.board) {
    const { onBoard } = walk;
    entries.push({
      id: 'board',
      label: t('whiteboard.open'),
      icon: <PencilSquareIcon className="h-4 w-4" />,
      onSelect: () => onBoard?.(thing.id, pick.side ?? 'front'),
    });
  }
  if (thing?.item === FOOSBALL_ITEM) entries.push(...tableEntries(foosball, blocked, t));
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
  const walking = walk ? walkEntries(pick, me, walk, t) : [];
  const byHand = walking.filter(entry => entry.id === 'carry');
  entries.push(...walking.filter(entry => entry.id !== 'carry'));
  // Dragged to another place from above, or carried there on foot: two ways, never one word for both.
  if (thing && mayMove(thing, me, walk)) {
    entries.push({
      id: 'move',
      label: t('roomShop.move'),
      icon: <ArrowsPointingOutIcon className="h-4 w-4" />,
      onSelect: () => actions.onMove(thing),
    });
  }
  entries.push(...byHand);
  if (thing && me !== null && thing.owner === me) {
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
 * The small menu at a click in the room: watch outside, drink water, water a plant, walk up to a thing
 * to use or carry it, move a thing to another place, take something off one's desk, send someone a gift, play foosball, choose a song at the music box, or dress up a snowman.
 */
export function RoomMenu({ pick, me, ownerName, blocked, onAct, onMove, onPutAway, gifts = null, music = null, foosball = null, walk = null, desk = null, bowls = null, onDecorate, onClose }: Props) {
  const { t } = useTranslation('office');
  const items = roomMenuEntries(pick, me, ownerName, blocked, t, { onAct, onMove, onPutAway, onDecorate }, gifts, music, foosball, walk, desk, bowls);
  if (items.length === 0) return null;
  const label = pick.person ? t(gifts ? 'gifts.menuLabel' : 'menu.person', { name: pick.person.name }) : pick.snowman ? t('snow.menuLabel') : pick.target === 'jukebox' ? t('music.box') : t('menu.label');
  return <RailMenu x={pick.x} y={pick.y} label={label} items={items} onClose={onClose} />;
}
