import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import toast from 'react-hot-toast';
import { BuildingOffice2Icon, Cog6ToothIcon, PowerIcon } from '@heroicons/react/24/outline';
import { PageHeader } from '@/components/AppShell/PageHeader';
import { Button } from '@/components/Button';
import { Tabs } from '@/components/Tabs';
import { useSettings } from '@/contexts/SettingsContext';
import { useStaticDocumentTitle } from '@/hooks';
import { useTheme } from '@/hooks/useTheme';
import { useTranslation } from '@/i18n';
import { Route } from '@/router/routes';
import { SettingKey } from '@/types/settings';
import { openSettingsAt } from '@/utils/openSettingsAt';
import { AdminCrown } from './AdminCrown';
import { ArrangePanel } from './ArrangePanel';
import { Leaderboard } from './Leaderboard';
import { chatBlock, OfficeChat } from './OfficeChat';
import { readHistoryOpen, writeHistoryOpen } from './OfficeChatHistory';
import { OfficeRoom, type ArrangeRequest, type PlaceThingRequest } from './OfficeRoom';
import { LookPanel } from './LookPanel';
import { useRoomMotion } from './motion';
import { MotionNote } from './MotionNote';
import {
  clockOffsetOf,
  formatTokens,
  giftsForSale,
  keepsArranging,
  keepsLooks,
  readRoomThings,
  readShop,
  readTheme,
  readViewGifts,
  readVisitor,
  roomPeople,
  shownState,
  stateCounts,
  withArrangement,
  withLook,
  withPreview,
  type OfficePerson,
  type OfficeView,
  type OfficeVisitor,
  type RoomThing,
  type ShopItem,
  type ShownState,
} from './officeTypes';
import { PlacePanel } from './PlacePanel';
import type { ActKind, Interaction } from './room/acts';
import type { RoomPlace } from './room/lounge';
import { RoomMenu, type GiftMenu } from './RoomMenu';
import { RoomShopPanel, type PlaceTarget } from './RoomShopPanel';
import type { ArrangeHandle, ArrangeListener } from './room/arrange';
import { deskKey, PLACES } from './room/desk';
import type { DeskSlot } from './room/items';
import { compactArrangement, sameArrangement, type DeskArrangement } from './room/places';
import { lookKey, readChoice, type LookChoice } from './room/look';
import type { OfficeScene, PersonLabel, PlaceHandle, PlaceListener, RoomPick } from './room/OfficeScene';
import { wearKey } from './room/wear';
import { ShopPanel } from './ShopPanel';
import { useOffice } from './useOffice';
import { useOfficeChat, useOfficeChatHistory, type OfficeChatMessage } from './useOfficeChat';

type AsideTab = 'office' | 'shop' | 'look';
/** The sides of the shop: things for the office, things for one's own desk, and clothes for one's figure. */
type ShopArea = 'room' | 'desk' | 'wear';

const DOT: Record<ShownState, string> = {
  working: 'bg-[#3fb468]',
  active: 'bg-[#4f9be8]',
  idle: 'bg-[#f0b43a]',
  meeting: 'bg-[#8a7cf5]',
  outOfOffice: 'bg-[#d9824b]',
  away: 'bg-transparent shadow-[inset_0_0_0_1.5px_#f0b43a]',
  offline: 'bg-text-tertiary/50',
};

/** The order of the people list: who works first, who sleeps last. */
const ORDER: Record<ShownState, number> = { working: 0, active: 1, idle: 2, meeting: 3, away: 4, outOfOffice: 5, offline: 6 };

/** A count that goes up every minute while `ticking`, so a label that says how long ago is said again. */
function useMinute(ticking: boolean): number {
  const [minute, setMinute] = useState(0);
  useEffect(() => {
    if (!ticking) return undefined;
    const timer = window.setInterval(() => setMinute(m => m + 1), 60_000);
    return () => window.clearInterval(timer);
  }, [ticking]);
  return minute;
}

/** A time of day, or a day and time when it was not today. */
function whenLabel(ms: number, locale: string, now: number): string {
  const date = new Date(ms);
  const sameDay = new Date(now).toDateString() === date.toDateString();
  try {
    return new Intl.DateTimeFormat(locale, sameDay
      ? { hour: '2-digit', minute: '2-digit' }
      : { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }).format(date);
  } catch {
    return date.toLocaleString();
  }
}

function StatusLine({ view }: { view: OfficeView }) {
  const { t } = useTranslation('office');
  const phase = view.status.phase;
  const tone = phase === 'connected' ? 'bg-[#3fb468]' : phase === 'unreachable' || phase === 'banned' ? 'bg-status-error' : 'bg-text-tertiary/50';
  return (
    <p className="m-0 flex items-start gap-2 text-xs text-text-secondary" role="status">
      <span className={`mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full ${tone}`} aria-hidden="true" />
      <span className="min-w-0" title={view.status.error ?? undefined}>
        {t(`status.${phase}`)}
        {view.notice && <span className="mt-1 block text-status-error">{view.notice}</span>}
      </span>
    </p>
  );
}

/** What stands over the room while there is no office to sit in: off, or no server address. */
function RoomCard({ view, onTurnOn, busy }: { view: OfficeView; onTurnOn: () => void; busy: boolean }) {
  const { t } = useTranslation('office');
  const off = !view.enabled;
  if (!off && view.status.phase !== 'noServer') return null;
  const key = off ? 'off' : 'noServer';
  return (
    <div className="pointer-events-none absolute inset-0 flex items-center justify-center p-6">
      <div className="pointer-events-auto w-full max-w-sm space-y-3 rounded-[14px] border border-border-subtle bg-surface-overlay/95 p-5 shadow-token-lg backdrop-blur-sm">
        <div className="flex items-center gap-2">
          <BuildingOffice2Icon className="h-5 w-5 text-text-tertiary" aria-hidden="true" />
          <h2 className="m-0 text-base font-semibold text-text-primary">{t(`${key}.title`)}</h2>
        </div>
        <p className="m-0 text-sm leading-relaxed text-text-secondary">{t(`${key}.body`)}</p>
        <div className="flex justify-end">
          {off ? (
            <Button variant="primary" size="lg" onClick={onTurnOn} disabled={busy}>
              <PowerIcon className="h-4 w-4" aria-hidden="true" />{t('off.turnOn')}
            </Button>
          ) : (
            <Button variant="line" size="lg" onClick={() => void openSettingsAt(Route.SETTINGS_SYSTEM)}>
              <Cog6ToothIcon className="h-4 w-4" aria-hidden="true" />{t('noServer.open')}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
}

/** Who visits the office today, and until when. */
function VisitorLine({ visitor, locale }: { visitor: OfficeVisitor; locale: string }) {
  const { t } = useTranslation('office');
  const until = new Date(visitor.until).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  return <p className="m-0 text-xs text-text-secondary">{t('visitor.line', { name: visitor.name, until })}</p>;
}

/**
 * The office: a small room where everyone on the same office server sits at a desk, working,
 * around or asleep, and beside it the daily token leaderboard. Global, like the Board.
 */
export function OfficePage() {
  const { t, i18n } = useTranslation('office');
  useStaticDocumentTitle(t('title'));
  const { view, update, buy, equip, updateLook, arrange, buyRoomItem, placeRoomItem, sendGift } = useOffice();
  const { isDark } = useTheme();
  const { settings } = useSettings();
  // Still with reduced motion or low-resource mode, unless Play anyway was chosen on this computer.
  const motion = useRoomMotion(settings[SettingKey.LOW_RESOURCE_MODE] === true);
  const still = motion.still;
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<AsideTab>('office');
  const [shopArea, setShopArea] = useState<ShopArea>('desk');
  const [preview, setPreview] = useState<ShopItem | null>(null);
  const [lookDraft, setLookDraft] = useState<LookChoice | null>(null);
  // Arranging the user's own desk: whether it is on, the room's handle on it, what stands on it, which
  // thing is chosen, where everything stands now, and what was just kept until the view says it too.
  const [arranging, setArranging] = useState(false);
  const [handle, setHandle] = useState<ArrangeHandle | null>(null);
  const [slots, setSlots] = useState<DeskSlot[]>([]);
  const [chosen, setChosen] = useState<DeskSlot | null>(null);
  const [placed, setPlaced] = useState<DeskArrangement>({});
  const [kept, setKept] = useState<DeskArrangement | null>(null);
  const [arrangeBusy, setArrangeBusy] = useState(false);
  const [arrangeError, setArrangeError] = useState<string | null>(null);
  // Placing a thing in the office's lounge: what, the room's handle on it, and how saving it goes.
  const [placing, setPlacing] = useState<PlaceTarget | null>(null);
  const [placeHandle, setPlaceHandle] = useState<PlaceHandle | null>(null);
  const [placeBusy, setPlaceBusy] = useState(false);
  const [placeError, setPlaceError] = useState<string | null>(null);
  // Where the thing being placed stands: among the desks or in the lounge.
  const [placeFloor, setPlaceFloor] = useState<'office' | 'lounge'>('lounge');
  // What was clicked in the room, while its menu is open.
  const [menu, setMenu] = useState<RoomPick | null>(null);
  const locale = i18n.language;
  const shop = readShop(view);
  const connected = view?.enabled === true && view.status.phase === 'connected';

  // A new list only when someone came, left, or changed state, name, desk or look, so the room is
  // not told the same thing at every push.
  const peopleKey = JSON.stringify(roomPeople(view)
    .map(p => [p.id, p.name, p.state, p.since ?? 0, p.you === true, deskKey(p.desk, p.arrangement), lookKey(p.look), wearKey(p.wear), p.seat ?? -1,
      p.away?.since ?? 0, p.calendar?.busy ?? '', p.calendar?.until ?? 0, p.active === true, p.admin === true]));
  const people = useMemo(() => roomPeople(view), [peopleKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // The things of the office, a new list only when one was bought, moved or put away.
  const thingsKey = JSON.stringify(readRoomThings(view));
  const things = useMemo(() => readRoomThings(view), [thingsKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // The season the server dresses the room for, and its visitor, a new object only when they change.
  const theme = readTheme(view);
  const visitorKey = JSON.stringify(readVisitor(view));
  const visitor = useMemo(() => readVisitor(view), [visitorKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // The gifts under way, a new list only when one was sent or one is over.
  const giftsKey = JSON.stringify(readViewGifts(view));
  const gifts = useMemo(() => readViewGifts(view), [giftsKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const counts = stateCounts(people);
  // In the shop the chosen item stands on the user's own desk (or is worn by their figure) until they
  // choose another; on the figure tab the user's own figure wears the look being edited.
  const shown = useMemo(() => {
    const base = tab === 'shop' && shopArea !== 'room' ? withPreview(people, preview) : tab === 'look' ? withLook(people, lookDraft) : people;
    return kept ? withArrangement(base, kept) : base;
  }, [people, preview, lookDraft, tab, shopArea, kept]);
  const mine = people.find(person => person.you);
  const me = mine?.id ?? null;
  const savedArrangement = mine?.arrangement;
  // A server that keeps arrangements, and the user in its room. Losing the connection for a while ends
  // nothing (Save then says why it cannot); the office turned off or its address gone does.
  const keepsDesk = keepsArranging(view) && me !== null;
  const canArrange = connected && keepsDesk;
  const dirty = !sameArrangement(compactArrangement(savedArrangement ?? {}, PLACES), placed);

  // The room calls these while the desk is arranged; they are made once.
  const listener = useMemo<ArrangeListener>(() => ({
    start: (things, arrangement) => {
      setSlots(things);
      setPlaced(arrangement);
    },
    select: setChosen,
    change: setPlaced,
    end: () => setArranging(false),
  }), []);
  const request = useMemo<ArrangeRequest | null>(
    () => (arranging && me ? { id: me, listener, onHandle: setHandle } : null),
    [arranging, me, listener],
  );

  const startArranging = () => {
    setPreview(null);
    setChosen(null);
    setSlots([]);
    setKept(null);
    setArrangeError(null);
    setArranging(true);
  };
  const cancelArranging = useCallback(() => {
    setArranging(false);
    setArrangeError(null);
  }, []);
  const saveArranging = async () => {
    if (!handle) return;
    if (!connected) {
      setArrangeError(t('arrange.notConnected'));
      return;
    }
    const next = handle.arrangement();
    setArrangeBusy(true);
    setArrangeError(null);
    try {
      const outcome = await arrange(next);
      if (outcome.refused) {
        setArrangeError(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
      } else {
        setKept(next);
        setArranging(false);
      }
    } catch (error) {
      setArrangeError(error instanceof Error ? error.message : String(error));
    } finally {
      setArrangeBusy(false);
    }
  };

  // What was kept stands in the room until the view has it too; then the view is the truth again.
  useEffect(() => {
    if (kept && !arranging && sameArrangement(kept, savedArrangement)) setKept(null);
  }, [kept, arranging, savedArrangement]);
  // Without an office server that keeps it there is nothing to keep it on.
  useEffect(() => {
    if (keepsDesk) return;
    setArranging(false);
    setKept(null);
  }, [keepsDesk]);
  // What is said in the office shows as a bubble over the speaker; the scene leaves out anyone
  // who is not in the room.
  const scene = useRef<OfficeScene | null>(null);
  const onScene = useCallback((drawn: OfficeScene | null) => { scene.current = drawn; }, []);
  const onChat = useCallback((message: OfficeChatMessage) => { scene.current?.say(message.user, message.text); }, []);
  // What someone asked to do in the room walks their figure there: told by the chat as it happens,
  // and by the presence (the newest of each person) to a page that opened after.
  const onInteraction = useCallback((interaction: Interaction) => { scene.current?.interact(interaction.user, interaction); }, []);
  const { say, interact } = useOfficeChat(onChat, onInteraction);
  // The chat's recent lines: open or closed as the user last left them on this computer, read again
  // when the office moves to another server.
  const [historyOpen, setHistoryOpen] = useState(readHistoryOpen);
  const toggleHistory = () => {
    const next = !historyOpen;
    setHistoryOpen(next);
    writeHistoryOpen(next);
  };
  const chatSource = view?.enabled ? view.url || null : null;
  const history = useOfficeChatHistory(chatSource, view?.me.id ?? null, historyOpen, clockOffsetOf(view));
  const nameOf = useCallback(
    (id: string) => people.find(person => person.id === id)?.name || id,
    [people],
  );
  useEffect(() => {
    for (const person of roomPeople(view)) {
      if (person.interaction) scene.current?.interact(person.id, person.interaction);
    }
  }, [view]);

  // Placing a thing: the room calls these, made once.
  const placeListener = useMemo<PlaceListener>(() => ({
    change: place => setPlaceFloor(place.floor === 'office' ? 'office' : 'lounge'),
    end: () => setPlacing(null),
  }), []);
  const placeRequest = useMemo<PlaceThingRequest | null>(
    () => (placing ? { request: placing, listener: placeListener, onHandle: setPlaceHandle } : null),
    [placing, placeListener],
  );
  const startPlacing = useCallback((target: PlaceTarget) => {
    setMenu(null);
    setPreview(null);
    setArranging(false);
    setPlaceError(null);
    setTab('shop');
    setShopArea('room');
    setPlacing(target);
  }, []);
  const cancelPlacing = useCallback(() => {
    setPlacing(null);
    setPlaceError(null);
  }, []);
  const confirmPlacing = async () => {
    if (!placeHandle || !placing) return;
    if (!connected) {
      setPlaceError(t('place.notConnected'));
      return;
    }
    const place: RoomPlace = placeHandle.place();
    setPlaceBusy(true);
    setPlaceError(null);
    try {
      const outcome = placing.id === undefined
        ? await buyRoomItem(placing.item, place)
        : await placeRoomItem(placing.id, place);
      if (outcome.refused) {
        setPlaceError(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
      } else {
        setPlacing(null);
      }
    } catch (error) {
      setPlaceError(error instanceof Error ? error.message : String(error));
    } finally {
      setPlaceBusy(false);
    }
  };
  // Without an office server that keeps things there is nothing to place.
  useEffect(() => {
    if (things === null) setPlacing(null);
  }, [things]);

  // A click in the room opens its menu; what the user can do there goes to the office server.
  const blocked = !connected ? t('acts.notConnected') : me === null ? t('acts.notInRoom') : arranging || placing ? t('acts.busy') : null;
  const deskUpClose = !(tab === 'office' || (tab === 'shop' && shopArea === 'room'));
  const doAct = useCallback(async (kind: ActKind, target: string) => {
    // The desk shown up close keeps the figure in its chair: back to the room to see it go.
    if (deskUpClose) setTab('office');
    try {
      const outcome = await interact(kind, target);
      if (outcome.refused) toast.error(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [deskUpClose, interact, t]);
  const putAway = useCallback(async (thing: RoomThing) => {
    try {
      const outcome = await placeRoomItem(thing.id, null);
      if (outcome.refused) toast.error(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [placeRoomItem, t]);
  const onPick = useCallback((pick: RoomPick | null) => setMenu(pick), []);
  const ownerName = menu?.thing ? people.find(person => person.id === menu.thing?.owner)?.name ?? null : null;

  // A gift to someone: the robot sets out with it once the office server took the tokens.
  const giveGift = useCallback(async (person: OfficePerson, item: string) => {
    if (deskUpClose) setTab('office');
    const gift = t(`shop.items.${item}`, { defaultValue: item });
    try {
      const outcome = await sendGift(person.id, item);
      if (outcome.refused) {
        toast.error(t(`gifts.refused.${outcome.refused}`, {
          defaultValue: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }),
        }));
      } else {
        toast.success(t('gifts.sent', { gift, name: person.name }));
      }
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [deskUpClose, sendGift, t]);
  // A gift for the user is told once, when it first shows up; those there when the page opened are not.
  const seenGifts = useRef<Set<number> | null>(null);
  useEffect(() => {
    if (gifts === null) return;
    const seen = seenGifts.current;
    seenGifts.current = new Set([...(seen ?? []), ...gifts.map(gift => gift.id)]);
    if (seen === null || me === null) return;
    for (const gift of gifts) {
      if (seen.has(gift.id) || gift.to !== me) continue;
      const from = people.find(person => person.id === gift.from)?.name ?? t('gifts.someone');
      toast(t('gifts.received', { name: from, gift: t(`shop.items.${gift.item}`, { defaultValue: gift.item }) }), { icon: '🎁' });
    }
  }, [gifts, me]); // eslint-disable-line react-hooks/exhaustive-deps

  // A label that says how long someone has been away is said again every minute.
  const offset = clockOffsetOf(view);
  const minute = useMinute(people.some(person => shownState(person) === 'away'));
  // What a click on a person offers: the gifts for sale, read when the menu opens.
  const giftMenu: GiftMenu | null = gifts === null || !menu?.person ? null : {
    items: giftsForSale(shop),
    balance: shop?.wallet.balance ?? 0,
    gifts,
    now: Date.now() + offset,
    locale,
    onSend: (person, item) => void giveGift(person, item),
  };
  const plainLabel = useCallback((person: OfficePerson): PersonLabel => {
    const name = person.you ? t('youName', { name: person.name }) : person.name;
    const shown = shownState(person);
    const now = Date.now();
    // The server's times, on this computer's clock.
    if ((shown === 'meeting' || shown === 'outOfOffice') && person.calendar) {
      const time = whenLabel(person.calendar.until - offset, locale, now);
      return { name, note: t(`note.${shown}`, { time }), title: t(`personTitle.${shown}`, { name: person.name, time }) };
    }
    if (shown === 'away' && person.away) {
      const since = person.away.since - offset;
      const minutes = Math.max(1, Math.round((now - since) / 60_000));
      const note = minutes < 60
        ? t('note.awayMinutes', { count: minutes })
        : t('note.awayHours', { count: Math.floor(minutes / 60) });
      return { name, note, title: t('personTitle.away', { name: person.name, time: whenLabel(since, locale, now) }) };
    }
    if (shown === 'active') return { name, title: t('personTitle.active', { name: person.name }) };
    const state = t(`states.${person.state}`);
    const title = person.since
      ? t(`personTitle.${person.state}`, { name: person.name, time: whenLabel(person.since, locale, now) })
      : t('personTitle.noTime', { name: person.name, state });
    return { name, title };
  }, [t, locale, offset, minute]); // eslint-disable-line react-hooks/exhaustive-deps
  // An office admin's label says so; the crown beside the name is the room's and the list's.
  const label = useCallback((person: OfficePerson): PersonLabel => {
    const plain = plainLabel(person);
    return person.admin ? { ...plain, title: t('admin.personTitle', { title: plain.title }) } : plain;
  }, [plainLabel, t]);

  const turnOn = () => {
    setBusy(true);
    void update({ enabled: true, informed: true }).catch(() => undefined).finally(() => setBusy(false));
  };

  const sorted = useMemo(() => [...people].sort((a, b) => (a.you ? -1 : b.you ? 1 : 0)
    || ORDER[shownState(a)] - ORDER[shownState(b)]
    || a.name.localeCompare(b.name, locale)), [people, locale]);

  const today = view ? view.today.input + view.today.output : 0;

  return (
    <div className="flex h-full flex-col bg-surface-base">
      <PageHeader title={t('title')} />
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <div className="relative min-h-[280px] min-w-0 flex-1">
          <OfficeRoom
            people={shown}
            night={isDark}
            still={still}
            label={label}
            focus={deskUpClose ? me : null}
            onScene={onScene}
            arrange={tab === 'shop' ? request : null}
            clockOffset={clockOffsetOf(view)}
            roomThings={things ?? undefined}
            onPick={onPick}
            placing={placeRequest}
            theme={theme}
            visitor={visitor}
            gifts={gifts}
          />
          {menu && (
            <RoomMenu
              pick={menu}
              me={me}
              ownerName={ownerName}
              blocked={blocked}
              onAct={(kind, target) => void doAct(kind, target)}
              onMove={thing => startPlacing({ item: thing.item, id: thing.id, place: thing.place })}
              onPutAway={thing => void putAway(thing)}
              gifts={giftMenu}
              onClose={() => setMenu(null)}
            />
          )}
          <MotionNote motion={motion} onPlayAnyway={motion.setPlayAnyway} />
          {view && <RoomCard view={view} onTurnOn={turnOn} busy={busy} />}
          <OfficeChat
            blocked={chatBlock(view)}
            say={say}
            history={history}
            historyOpen={historyOpen}
            onToggleHistory={toggleHistory}
            me={view?.me.id ?? null}
            nameOf={nameOf}
            locale={locale}
          />
        </div>
        <aside className="flex max-h-[45%] shrink-0 flex-col gap-5 overflow-y-auto border-t border-border-default bg-surface-sunken p-4 md:max-h-none md:w-[320px] md:border-s md:border-t-0">
          <Tabs
            items={[
              { id: 'office', label: t('tabs.office') },
              { id: 'shop', label: t('tabs.shop') },
              { id: 'look', label: t('tabs.look') },
            ]}
            value={tab}
            onSelect={next => {
              setTab(next);
              if (next !== 'shop') {
                setPreview(null);
                cancelArranging();
                cancelPlacing();
              }
              if (next !== 'look') setLookDraft(null);
            }}
            label={t('tabs.label')}
            look="segmented"
            size="sm"
            fill
          />
          {tab === 'look' ? (
            <LookPanel
              id={me ?? view?.me.id ?? ''}
              saved={readChoice(view?.look)}
              connected={connected}
              night={isDark}
              keepsLooks={keepsLooks(view)}
              admin={shop?.admin === true}
              draft={lookDraft}
              onDraft={setLookDraft}
              save={updateLook}
            />
          ) : tab === 'shop' && placing ? (
            <PlacePanel
              handle={placeHandle}
              item={placing.item}
              price={placing.id === undefined ? shop?.items.find(item => item.id === placing.item)?.price : undefined}
              balance={shop?.wallet.balance ?? 0}
              locale={locale}
              busy={placeBusy}
              error={placeError}
              onConfirm={() => void confirmPlacing()}
              onCancel={cancelPlacing}
              floor={placeHandle ? placeFloor : null}
            />
          ) : tab === 'shop' && arranging ? (
            <ArrangePanel
              handle={handle}
              slots={slots}
              selected={chosen}
              dirty={dirty}
              busy={arrangeBusy}
              error={arrangeError}
              onSave={() => void saveArranging()}
              onCancel={cancelArranging}
            />
          ) : tab === 'shop' ? (
            <>
              <Tabs
                items={[
                  { id: 'room', label: t('shopTabs.room') },
                  { id: 'desk', label: t('shopTabs.desk') },
                  { id: 'wear', label: t('shopTabs.wear') },
                ]}
                value={shopArea}
                onSelect={next => {
                  setShopArea(next);
                  setPreview(null);
                }}
                label={t('shopTabs.label')}
                look="segmented"
                size="sm"
                fill
              />
              {shopArea === 'room' ? (
                <RoomShopPanel
                  shop={shop}
                  things={things}
                  me={me}
                  connected={connected}
                  night={isDark}
                  locale={locale}
                  onPlace={startPlacing}
                  putAway={id => placeRoomItem(id, null)}
                />
              ) : (
                <ShopPanel
                  shop={shop}
                  connected={connected}
                  night={isDark}
                  locale={locale}
                  selected={preview}
                  onSelect={setPreview}
                  buy={buy}
                  equip={equip}
                  onArrange={canArrange ? startArranging : undefined}
                  area={shopArea}
                />
              )}
            </>
          ) : (
            <>
              {view && (
                <div className="space-y-2">
                  <StatusLine view={view} />
                  <p className="m-0 text-xs text-text-secondary">
                    {t('counts', counts)}
                  </p>
                  {view.enabled && (
                    <p className="m-0 text-xs text-text-secondary">
                      {t('today', { tokens: formatTokens(today, locale) })}
                    </p>
                  )}
                  {visitor && <VisitorLine visitor={visitor} locale={locale} />}
                </div>
              )}
              <Leaderboard board={view?.enabled ? view.leaderboard : null} locale={locale} />
              <section aria-labelledby="office-people-title" className="space-y-2">
                <h2 id="office-people-title" className="m-0 text-sm font-semibold text-text-primary">{t('people.title')}</h2>
                {sorted.length === 0 ? (
                  <p className="text-xs text-text-tertiary">{t('people.empty')}</p>
                ) : (
                  <ul className="m-0 list-none space-y-0.5 p-0">
                    {sorted.map(person => {
                      const { name, title, note } = label(person);
                      const shown = shownState(person);
                      return (
                        <li key={person.id} className="flex items-center gap-2 rounded-[6px] px-1.5 py-1 text-xs text-text-secondary" title={title}>
                          <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${DOT[shown]}`} aria-hidden="true" />
                          <span className="flex min-w-0 flex-1 items-center gap-1">
                            <span className={`min-w-0 truncate ${person.you ? 'font-semibold text-text-primary' : ''}`}>{name}</span>
                            {person.admin && <AdminCrown label={t('admin.mark')} />}
                          </span>
                          <span className="shrink-0 text-text-tertiary">{note ?? t(`states.${shown}`)}</span>
                        </li>
                      );
                    })}
                  </ul>
                )}
                {view?.enabled && view.status.phase !== 'connected' && people.length === 1 && (
                  <p className="text-caption text-text-tertiary">{t('room.alone')}</p>
                )}
              </section>
            </>
          )}
        </aside>
      </div>
    </div>
  );
}
