import { ArrowsPointingOutIcon, ArchiveBoxArrowDownIcon, BeakerIcon, EyeIcon, SparklesIcon } from '@heroicons/react/24/outline';
import { RailMenu, type RailMenuEntry } from '@/components/AppShell/RailMenu';
import { useTranslation } from '@/i18n';
import type { RoomThing } from './officeTypes';
import type { ActKind } from './room/acts';
import type { RoomPick } from './room/OfficeScene';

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
  onClose: () => void;
}

const ACT_ICON: Record<ActKind, JSX.Element> = {
  watch: <EyeIcon className="h-4 w-4" />,
  drink: <BeakerIcon className="h-4 w-4" />,
  water: <SparklesIcon className="h-4 w-4" />,
};

/** The entries of the menu of a click in the room, as plain data: what was clicked and what can be done. */
export function roomMenuEntries(
  pick: RoomPick,
  me: string | null,
  ownerName: string | null,
  blocked: string | null,
  t: (key: string, options?: Record<string, unknown>) => string,
  actions: Pick<Props, 'onAct' | 'onMove' | 'onPutAway'>,
): RailMenuEntry[] {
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

/** The small menu at a click in the room: watch outside, drink water, water a plant, move one's own thing. */
export function RoomMenu({ pick, me, ownerName, blocked, onAct, onMove, onPutAway, onClose }: Props) {
  const { t } = useTranslation('office');
  const items = roomMenuEntries(pick, me, ownerName, blocked, t, { onAct, onMove, onPutAway });
  if (items.length === 0) return null;
  return <RailMenu x={pick.x} y={pick.y} label={t('menu.label')} items={items} onClose={onClose} />;
}
