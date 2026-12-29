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
import { ArrangePanel } from './ArrangePanel';
import { BelongingsPanel } from './BelongingsPanel';
import { Leaderboard } from './Leaderboard';
import { chatBlock, OfficeChat } from './OfficeChat';
import { readHistoryOpen, writeHistoryOpen } from './OfficeChatHistory';
import { OfficeCover, OfficeRoom, type ArrangeRequest, type PlaceThingRequest } from './OfficeRoom';
import { FOOSBALL_ITEM, inviteBlock, matchAt, sideOf, type FoosballMatch } from './foosball/foosball';
import { FoosballScores } from './foosball/FoosballScores';
import { useOfficeFoosball } from './foosball/OfficeFoosball';
import { LookPanel } from './LookPanel';
import { useRoomLight } from './light';
import { useRoomMotion } from './motion';
import { MotionNote } from './MotionNote';
import { MusicDialog } from './MusicDialog';
import { MusicPlayer } from './MusicPlayer';
import {
  chatMentionsOf,
  clockOffsetOf,
  formatTokens,
  giftsForSale,
  keepsArranging,
  keepsLooks,
  readRoomThings,
  readShop,
  readTheme,
  readViewGifts,
  readViewMusic,
  readViewBoard, readViewBowls, readViewSnowmen,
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
import { RoomMenu, type BowlsMenu, type FoosballMenu, type GiftMenu, type MusicMenu } from './RoomMenu';
import { levelAt } from './room/bowls';
import { RoomShopPanel, type PlaceTarget } from './RoomShopPanel';
import type { ArrangeHandle, ArrangeListener } from './room/arrange';
import { deskKey, PLACES } from './room/desk';
import { isCopy, type DeskKey } from './room/deskKeys';
import { deskOutline } from './room/deskOutlines';
import { deskCount, deskSpot, shownColor, type DeskSpot } from './room/deskSpots';
import { splitColor } from './room/itemColors';
import { compactArrangement, sameArrangement, type DeskArrangement, type DeskPlace } from './room/places';
import { lookKey, readChoice, type LookChoice } from './room/look';
import { playingAt, songOf, waitingAt, type Song } from './room/music';
import type { OfficeScene, PersonLabel, PlaceHandle, PlaceListener, RoomPick, VisitorTalk } from './room/OfficeScene';
import type { SnowAction } from './room/snowman';
import { WHITEBOARD, type BoardAction, type BoardSide } from './room/whiteboard';
import { VISITOR_ID, VISITOR_WORDS, visitWord } from './room/visitor';
import { wearKey } from './room/wear';
import { deskOffer, drawableItems, ShopPanel } from './ShopPanel';
import { useOffice, type ShopOutcome } from './useOffice';
import { useRoam } from './useRoam';
import { promptLines, WalkBar } from './WalkBar';
import { WhiteboardDialog } from './WhiteboardDialog';
import { HISTORY_MAX, useOfficeChat, useOfficeChatHistory, type OfficeChatHistory as ChatHistory, type OfficeChatMessage } from './useOfficeChat';

type AsideTab = 'office' | 'things' | 'shop' | 'look';
/** The sides of the shop and of the user's own things: things for the office, things for one's own desk, and clothes for one's figure. */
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

const NO_VISITOR_LINES: { since: number; lines: OfficeChatMessage[] } = { since: 0, lines: [] };

/** The first word of a name, as the visitor calls someone; the name itself when it has none. */
export function firstName(name: string): string {
  return name.trim().split(/\s+/)[0] || name;
}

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
  const tone = phase === 'connected' ? 'bg-[#3fb468]' : phase === 'unreachable' || phase === 'banned' ? 'bg-state-error-fg' : 'bg-text-tertiary/50';
  return (
    <p className="m-0 flex items-start gap-2 text-xs text-text-secondary" role="status">
      <span className={`mt-[5px] h-1.5 w-1.5 shrink-0 rounded-full ${tone}`} aria-hidden="true" />
      <span className="min-w-0" title={view.status.error ?? undefined}>
        {t(`status.${phase}`)}
        {view.notice && <span className="mt-1 block text-state-error-fg">{view.notice}</span>}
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
            <Button variant="line" size="lg" onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'office-server' })}>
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
  const { view, update, buy, equip, updateLook, arrange, buyRoomItem, placeRoomItem, switchRoomItem, sendGift, buyCoin, playSong, buildSnowman, askBoard } = useOffice();
  const { isDark } = useTheme();
  const { settings } = useSettings();
  // Still with reduced motion or low-resource mode, unless Play anyway was chosen on this computer.
  const motion = useRoomMotion(settings[SettingKey.LOW_RESOURCE_MODE] === true);
  const still = motion.still;
  // By day or at night: the theme's, unless the room's own button chose otherwise on this computer.
  const light = useRoomLight(isDark);
  const [busy, setBusy] = useState(false);
  const [tab, setTab] = useState<AsideTab>('office');
  const [shopArea, setShopArea] = useState<ShopArea>('desk');
  const [preview, setPreview] = useState<ShopItem | null>(null);
  // The colour chosen for it, when it comes in colours and none stands on the desk yet.
  const [previewColor, setPreviewColor] = useState<string | null>(null);
  const choosePreview = useCallback((item: ShopItem | null) => {
    setPreview(item);
    setPreviewColor(null);
  }, []);
  const [lookDraft, setLookDraft] = useState<LookChoice | null>(null);
  // Arranging the user's own desk: whether it is on, the room's handle on it, what stands on it, which
  // thing is chosen, where everything stands now, and what was just kept until the view says it too.
  const [arranging, setArranging] = useState(false);
  const [handle, setHandle] = useState<ArrangeHandle | null>(null);
  const [slots, setSlots] = useState<DeskKey[]>([]);
  const [chosen, setChosen] = useState<DeskKey | null>(null);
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
  const [placeFloor, setPlaceFloor] = useState<'office' | 'lounge'>('office');
  // What was clicked in the room, while its menu is open.
  const [menu, setMenu] = useState<RoomPick | null>(null);
  const locale = i18n.language;
  const shop = readShop(view);
  const connected = view?.enabled === true && view.status.phase === 'connected';

  // Nothing to show of the room yet: this window has not heard of the office, or the office not of the
  // people in it. Its first answer ends that, also when it is that nobody can be reached.
  // The page comes first and the room right after it: building the room keeps the window busy for a
  // moment, and the click that opened the page must not wait for that.
  const [pageShown, setPageShown] = useState(false);
  useEffect(() => {
    let timer = 0;
    const frame = requestAnimationFrame(() => { timer = window.setTimeout(() => setPageShown(true)); });
    return () => {
      cancelAnimationFrame(frame);
      window.clearTimeout(timer);
    };
  }, []);
  const opening = !pageShown || view === null || (view.enabled && view.status.phase === 'connecting' && !view.people?.length);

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
  // The cats' bowls, new only when one was filled.
  const bowlsKey = JSON.stringify(readViewBowls(view));
  const bowls = useMemo(() => readViewBowls(view), [bowlsKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // The snowmen at New Year, a new list only when one was rolled, moved, stacked, dressed or melted.
  const snowmenKey = JSON.stringify(readViewSnowmen(view));
  const snowmen = useMemo(() => readViewSnowmen(view), [snowmenKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // What is written on the whiteboards, a new object only when a note came or went.
  const boardKey = JSON.stringify(readViewBoard(view));
  const board = useMemo(() => readViewBoard(view), [boardKey]); // eslint-disable-line react-hooks/exhaustive-deps
  // The whiteboard that is open, by the id of the thing, and which of its faces.
  const [openBoard, setOpenBoard] = useState<{ id: number; side: BoardSide } | null>(null);
  // The music box, a new object only when a song or a coin came or went.
  const musicKey = JSON.stringify(readViewMusic(view));
  const music = useMemo(() => readViewMusic(view), [musicKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const [choosingSong, setChoosingSong] = useState(false);
  // The foosball table: its matches, their players and the frames of what they play.
  const { foosball, open: openFoosball, playing: playingHere, resume: resumeMatch } = useOfficeFoosball();
  const matches = foosball?.matches;
  const onFoosballFrame = useCallback((match: FoosballMatch, frame: number[]) => scene.current?.showFoosball(match.table, frame), []);
  const counts = stateCounts(people);
  const mine = people.find(person => person.you);
  // Where the chosen desk item would go on the user's own desk as it stands: its slot, or a copy of it
  // at a free place; null when the desk has no room for it.
  const keepsCopies = shop?.copies !== undefined;
  const spot = useMemo(
    () => (preview && preview.area === undefined ? deskSpot(preview.id, mine?.desk, kept ?? mine?.arrangement, deskOutline, keepsCopies) : undefined),
    [preview, mine?.desk, mine?.arrangement, kept, keepsCopies],
  );
  // A desk item is tried on the desk only where it could go: never over what stands there.
  const tried = preview && shop && preview.area === undefined
    ? (() => {
      const offer = deskOffer(shop, preview, spot);
      return offer.room && (offer.buy !== null || offer.putOn) ? preview : null;
    })()
    : preview;
  const triedColor = tried && shop ? shownColor(tried.id, shop.equipped, previewColor) : null;
  // In the shop the chosen item stands on the user's own desk (or is worn by their figure) until they
  // choose another; on the figure tab the user's own figure wears the look being edited.
  // What was kept goes first, so a thing tried at a place of the desk keeps it.
  const shown = useMemo(() => {
    const base = kept ? withArrangement(people, kept) : people;
    return tab === 'shop' && shopArea !== 'room' && !arranging ? withPreview(base, tried, spot, triedColor) : tab === 'look' ? withLook(base, lookDraft) : base;
  }, [people, tried, triedColor, spot, lookDraft, tab, shopArea, kept, arranging]);
  const me = mine?.id ?? null;
  const savedArrangement = mine?.arrangement;
  // A server that keeps arrangements, and the user in its room. Losing the connection for a while ends
  // nothing (Save then says why it cannot); the office turned off or its address gone does.
  const keepsDesk = keepsArranging(view) && me !== null;
  const canArrange = connected && keepsDesk;
  const dirty = !sameArrangement(compactArrangement(savedArrangement ?? {}, PLACES), placed);

  // A thing bought or put at a place of the desk stands there at once: the shop's answer has no
  // arrangement, and the next presence brings it, when `kept` equals the view and is let go, as after a
  // save. A copy taken off loses its place on the server, so here too.
  const keepPlace = useCallback((slot: string, place: DeskPlace | null) => {
    setKept(current => {
      const base = current ?? savedArrangement ?? {};
      if (place) return { ...base, [slot]: place };
      if (!isCopy(slot) || !(slot in base)) return current;
      return Object.fromEntries(Object.entries(base).filter(([key]) => key !== slot));
    });
  }, [savedArrangement]);
  const buyItem = useCallback(async (item: string, spot?: DeskSpot | null) => {
    const outcome = await buy(item, spot);
    if (!outcome.refused && spot?.place) keepPlace(spot.slot, spot.place);
    return outcome;
  }, [buy, keepPlace]);
  const equipItem = useCallback(async (slot: string, item: string | null, place?: DeskPlace | null) => {
    const outcome = await equip(slot, item, place);
    if (!outcome.refused && (place || item === null)) keepPlace(slot, item === null ? null : place ?? null);
    return outcome;
  }, [equip, keepPlace]);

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

  // A thing to choose once the room has the desk in hand: the one clicked there, or the one just put on it.
  const toChoose = useRef<DeskKey | null>(null);
  useEffect(() => {
    const key = toChoose.current;
    if (!handle || !key || !slots.includes(key)) return;
    toChoose.current = null;
    handle.select(key);
  }, [handle, slots]);
  const startArranging = (first: DeskKey | null = null) => {
    toChoose.current = first;
    setMenu(null);
    if (tab !== 'shop') setTab('things');
    setShopArea('desk');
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

  // Things are taken off the desk and put on it while it is arranged, too: at once, as everywhere else.
  const askWhileArranging = async (run: () => Promise<ShopOutcome>) => {
    setArrangeBusy(true);
    setArrangeError(null);
    try {
      const outcome = await run();
      if (outcome.refused) setArrangeError(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
    } catch (error) {
      setArrangeError(error instanceof Error ? error.message : String(error));
    } finally {
      setArrangeBusy(false);
    }
  };
  // Where a thing of the user's would go on the desk as it stands, moved things and all.
  const spotFor = useCallback(
    (item: string) => deskSpot(item, mine?.desk, arranging ? placed : kept ?? mine?.arrangement, deskOutline, keepsCopies),
    [mine?.desk, mine?.arrangement, arranging, placed, kept, keepsCopies],
  );
  const ownNames = useMemo(() => Object.fromEntries(Object.entries(shop?.equipped ?? {}).map(([slot, item]) => {
    const id = splitColor(item).item;
    return [slot, t(`shop.items.${id}`, { defaultValue: id })];
  })), [shop?.equipped, t]);
  const spare = useMemo(() => (arranging && shop
    ? drawableItems(shop)
      .filter(item => {
        const { owned, onDesk } = deskCount(item.id, shop.owned, shop.copies, shop.equipped);
        return owned > onDesk;
      })
      .map(item => ({ item: item.id, name: t(`shop.items.${item.id}`, { defaultValue: item.id }), fits: spotFor(item.id) !== null }))
    : []), [arranging, shop, spotFor, t]);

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
  // The chat's recent lines: open or closed as the user last left them on this computer, read again
  // when the office moves to another server.
  const [historyOpen, setHistoryOpen] = useState(readHistoryOpen);
  const toggleHistory = () => {
    const next = !historyOpen;
    setHistoryOpen(next);
    writeHistoryOpen(next);
  };
  const { say, interact } = useOfficeChat(onChat, onInteraction, historyOpen);
  const chatSource = view?.enabled ? view.url || null : null;
  const history = useOfficeChatHistory(chatSource, view?.me.id ?? null, historyOpen, clockOffsetOf(view));
  // What the visitor says to the people they stop behind: over their figure, and in the chat's recent
  // lines while they visit. Worked out on every computer alike, never sent to the office server.
  const [visitorLines, setVisitorLines] = useState<{ since: number; lines: OfficeChatMessage[] }>(NO_VISITOR_LINES);
  const visitorRef = useRef(visitor);
  useEffect(() => {
    visitorRef.current = visitor;
    if (!visitor) setVisitorLines(NO_VISITOR_LINES);
  }, [visitor]);
  const onVisitorTalk = useCallback((talk: VisitorTalk) => {
    const visiting = visitorRef.current;
    if (!visiting) return;
    const word = visitWord(visiting.since / 1000, talk.slot, VISITOR_WORDS);
    const text = t(`visitor.words.${word}`, { name: firstName(talk.person.name) });
    scene.current?.say(VISITOR_ID, text);
    const id = -(talk.slot + 1);
    setVisitorLines(current => {
      const lines = current.since === visiting.since ? current.lines : [];
      if (lines.some(line => line.id === id)) return current;
      return { since: visiting.since, lines: [...lines, { id, user: VISITOR_ID, text, at: talk.at }].slice(-HISTORY_MAX) };
    });
  }, [t]);
  const visiting = visitor && visitorLines.since === visitor.since ? visitorLines.lines : null;
  const chatHistory: ChatHistory = visiting && visiting.length > 0
    ? { ...history, lines: [...history.lines, ...visiting].sort((a, b) => a.at - b.at) }
    : history;
  const nameOf = useCallback(
    (id: string) => (id === VISITOR_ID ? visitor?.name ?? id : people.find(person => person.id === id)?.name || id),
    [people, visitor],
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
    // Back to where it was asked for once it stands.
    setTab(current => (current === 'things' ? current : 'shop'));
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
  const deskUpClose = !(tab === 'office' || (tab !== 'look' && shopArea === 'room'));

  // Walking about: the user's figure gets up and goes where the keys and clicks say (useRoam.ts).
  const roam = useRoam({ scene, view, me, connected, still: still || playingHere !== null, place: placeRoomItem, toggle: switchRoomItem });
  const walkBlocked = me === null ? t('acts.notInRoom') : still ? t('walk.still') : arranging || placing ? t('acts.busy') : null;
  const { start: startRoam } = roam;
  const walk = useCallback((target?: string, carry?: boolean) => {
    if (!startRoam(target, carry)) return;
    setMenu(null);
    // The room as a whole again: the shop's and the figure's sides show the desk up close.
    setTab('office');
    setPreview(null);
    setLookDraft(null);
  }, [startRoam]);
  // What is in reach is written over it, with its keys.
  const nearTarget = roam.state?.near?.target;
  const nearOff = nearTarget !== undefined && things?.some(thing => `item.${thing.id}` === nearTarget && thing.off === true) === true;
  const prompt = JSON.stringify(promptLines(roam.state, nearOff, t));
  useEffect(() => {
    scene.current?.setPrompt(JSON.parse(prompt) as { key: string; text: string }[]);
  }, [prompt]);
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
  const takeOffDesk = useCallback(async (slot: string, item: string) => {
    try {
      const outcome = await equipItem(slot, null);
      if (outcome.refused) toast.error(t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }));
      else toast.success(t('shop.takenOff', { name: t(`shop.items.${splitColor(item).item}`) }));
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [equipItem, t]);
  const canWrite = board !== null;
  const onPick = useCallback((pick: RoomPick | null) => {
    // Walked up to, a whiteboard opens at once.
    if (pick?.walked && pick.thing?.item === WHITEBOARD && canWrite) setOpenBoard({ id: pick.thing.id, side: pick.side ?? 'front' });
    else setMenu(pick);
  }, [canWrite]);
  const boardShown = board !== null && things?.some(thing => thing.id === openBoard?.id && thing.item === WHITEBOARD) ? openBoard : null;
  const writing = roam.state?.doing === 'write';
  const { use: putPenDown } = roam;
  const closeBoard = useCallback(() => {
    setOpenBoard(null);
    if (writing) putPenDown();
  }, [writing, putPenDown]);
  const boardAct = useCallback(async (action: BoardAction): Promise<string | null> => {
    try {
      const { refused } = await askBoard(action);
      return refused
        ? t(`whiteboard.refused.${refused}`, { defaultValue: t(`shop.refused.${refused}`, { defaultValue: t('shop.refused.other') }) })
        : null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  }, [askBoard, t]);
  const owner = menu?.thing?.owner ?? menu?.snowman?.by ?? null;
  const ownerName = owner !== null ? people.find(person => person.id === owner)?.name ?? null : null;

  // What the user does with the snow goes to the office server; refused, what was done here goes back.
  const snowAction = useCallback(async (action: SnowAction) => {
    try {
      const outcome = await buildSnowman(action);
      if (outcome.refused) {
        scene.current?.forgetSnow();
        toast.error(t(`snow.refused.${outcome.refused}`, {
          defaultValue: t(`shop.refused.${outcome.refused}`, { defaultValue: t('shop.refused.other') }),
        }));
      }
    } catch (error) {
      scene.current?.forgetSnow();
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }, [buildSnowman, t]);
  const onSnowman = useCallback((action: SnowAction) => void snowAction(action), [snowAction]);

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
  // The music box: a coin for tokens, a song for a coin. Each says why not, or null once it is done.
  const askMusic = useCallback(async (question: () => Promise<ShopOutcome>): Promise<string | null> => {
    try {
      const { refused } = await question();
      return refused
        ? t(`music.refused.${refused}`, { defaultValue: t(`shop.refused.${refused}`, { defaultValue: t('shop.refused.other') }) })
        : null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  }, [t]);
  const chooseSong = useCallback(() => setChoosingSong(true), []);
  const putSongOn = useCallback(async (song: Song): Promise<string | null> => {
    let next = false;
    const why = await askMusic(async () => {
      const outcome = await playSong(song.id);
      const box = readViewMusic(outcome.view);
      const now = Date.now() + clockOffsetOf(outcome.view);
      // Something else plays first; the few seconds before a song that is next are no queue.
      next = box !== null && (playingAt(box.plays, now) !== null || waitingAt(box.plays, now).length > 1);
      return outcome;
    });
    if (why === null) toast.success(t(next ? 'music.queued' : 'music.started', { title: song.title }));
    return why;
  }, [askMusic, playSong, t]);
  const coinFromMenu = useCallback(async () => {
    const why = await askMusic(buyCoin);
    if (why === null) toast.success(t('music.coinBought'));
    else toast.error(why);
  }, [askMusic, buyCoin, t]);
  // An office whose box was turned off has nothing to choose from.
  useEffect(() => {
    if (music === null) setChoosingSong(false);
  }, [music]);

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
      const what = { name: from, gift: t(`shop.items.${gift.item}`, { defaultValue: gift.item }) };
      toast(gift.tokens
        ? t('gifts.receivedTokens', { ...what, tokens: formatTokens(gift.tokens, locale) })
        : t('gifts.received', what), { icon: '🎁' });
    }
  }, [gifts, me]); // eslint-disable-line react-hooks/exhaustive-deps

  // A label that says how long someone has been away is said again every minute.
  const offset = clockOffsetOf(view);
  const minute = useMinute(people.some(person => shownState(person) === 'away'));
  // What a click on a person offers: the gifts for sale, read when the menu opens.
  const giftMenu: GiftMenu | null = gifts === null || !menu?.person ? null : {
    items: giftsForSale(shop),
    balance: shop?.wallet.balance ?? 0,
    shares: shop?.wallet.received !== undefined,
    gifts,
    now: Date.now() + offset,
    locale,
    onSend: (person, item) => void giveGift(person, item),
  };
  // What a click on a bowl of the cats offers, read when the menu opens.
  const bowlsMenu: BowlsMenu | null = bowls && menu?.target.startsWith('bowl.') ? {
    levelOf: id => levelAt(bowls[id].at, bowls[id].lasts, (Date.now() + offset) / 1000),
    filledBy: id => people.find(person => person.id === bowls[id].by)?.name ?? null,
    locale,
  } : null;
  // What a click on the music box offers, read when the menu opens.
  const musicPlay = music && menu?.target === 'jukebox' ? playingAt(music.plays, Date.now() + offset) : null;
  const musicMenu: MusicMenu | null = music && menu?.target === 'jukebox' ? {
    playing: musicPlay ? songOf(music, musicPlay)?.title ?? null : null,
    coins: music.coins,
    coinPrice: music.coinPrice,
    balance: shop?.wallet.balance ?? 0,
    locale,
    onChoose: chooseSong,
    onBuyCoin: () => void coinFromMenu(),
  } : null;
  // What a click on a foosball table or on a colleague offers.
  const tables = things?.filter(thing => thing.item === FOOSBALL_ITEM && thing.place !== null) ?? [];
  const clickedTable = menu?.thing?.item === FOOSBALL_ITEM ? menu.thing.id : null;
  const foosballMenu: FoosballMenu | null = foosball === null || !(clickedTable !== null || menu?.person) ? null : (() => {
    const match = clickedTable === null ? null : matchAt(foosball, clickedTable);
    // Someone is called to a table nobody plays on, if there is one.
    const table = clickedTable ?? (tables.find(one => matchAt(foosball, one.id) === null) ?? tables[0])?.id ?? null;
    return {
      match,
      names: match ? [nameOf(match.by), match.to ? nameOf(match.to) : t('foosball.computerShort')] : ['', ''],
      mine: match !== null && sideOf(match, me) !== null && match.id !== playingHere,
      coins: foosball.coins,
      hasTable: table !== null,
      personBlock: menu?.person ? inviteBlock(foosball, menu.person) : null,
      onPlay: () => { if (table !== null) openFoosball(table, menu?.person?.id); },
      onResume: () => { if (match) resumeMatch(match); },
    };
  })();
  const label = useCallback((person: OfficePerson): PersonLabel => {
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

  const turnOn = () => {
    setBusy(true);
    void update({ enabled: true, informed: true }).catch(() => undefined).finally(() => setBusy(false));
  };

  const sorted = useMemo(() => [...people].sort((a, b) => (a.you ? -1 : b.you ? 1 : 0)
    || ORDER[shownState(a)] - ORDER[shownState(b)]
    || a.name.localeCompare(b.name, locale)), [people, locale]);

  const today = view ? view.today.input + view.today.output : 0;

  return (
    <div className="scene-through flex h-full flex-col bg-surface-base">
      <PageHeader back title={t('title')} />
      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <div className="relative min-h-[280px] min-w-0 flex-1">
          {opening ? <OfficeCover /> : (
            <OfficeRoom
              people={shown}
              night={light.night}
              onToggleNight={light.toggle}
              // Behind a foosball match over the window nobody sees the room: it need not be drawn.
              still={still || playingHere !== null}
              label={label}
              focus={deskUpClose ? me : null}
              onScene={onScene}
              arrange={request}
              clockOffset={clockOffsetOf(view)}
              roomThings={things ?? undefined}
              onPick={onPick}
              placing={placeRequest}
              theme={theme}
              visitor={visitor}
              gifts={gifts}
              music={music?.plays ?? null}
              foosball={matches}
              onVisitorTalk={onVisitorTalk}
              bowls={bowls}
              snowmen={snowmen}
              board={board}
              onSnowman={blocked === null ? onSnowman : undefined}
              walkBar={roam.state ? <WalkBar roam={roam} off={nearOff} /> : null}
              walkButton={roam.state ? null : (
                <Button
                  variant="primary"
                  shape="pill"
                  onClick={() => walk()}
                  disabled={walkBlocked !== null}
                  title={walkBlocked ?? t('walk.startTitle')}
                  data-office-walk
                >
                  {t('walk.start')}
                </Button>
              )}
            />
          )}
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
              music={musicMenu}
              foosball={foosballMenu}
              walk={{
                blocked: walkBlocked,
                carryAll: roam.carryAll,
                onUse: target => walk(target),
                onCarry: target => walk(target, true),
                board: canWrite,
                onBoard: (id, side) => setOpenBoard({ id, side }),
              }}
              desk={shop ? { equipped: shop.equipped, onTakeOff: (slot, item) => void takeOffDesk(slot, item), onArrange: canArrange ? startArranging : undefined } : null}
              bowls={bowlsMenu}
              onDecorate={(snowman, part, on) => void snowAction({ action: 'decorate', id: snowman.id, part, on })}
              onClose={() => setMenu(null)}
            />
          )}
          {board && boardShown !== null && (
            <WhiteboardDialog
              board={board}
              id={boardShown.id}
              side={board.sides ? boardShown.side : 'front'}
              me={me}
              locale={locale}
              blocked={blocked}
              onSide={side => setOpenBoard({ id: boardShown.id, side })}
              onAct={boardAct}
              onClose={closeBoard}
            />
          )}
          {choosingSong && music && (
            <MusicDialog
              box={music}
              offset={offset}
              balance={shop?.wallet.balance ?? 0}
              me={me}
              nameOf={nameOf}
              locale={locale}
              blocked={blocked}
              onBuyCoin={() => askMusic(buyCoin)}
              onPlay={putSongOn}
              onClose={() => setChoosingSong(false)}
            />
          )}
          {matches && <FoosballScores matches={matches} moving={!still && playingHere === null} nameOf={nameOf} onFrame={onFoosballFrame} />}
          <MotionNote motion={motion} onPlayAnyway={motion.setPlayAnyway} />
          {view && <RoomCard view={view} onTurnOn={turnOn} busy={busy} />}
          <OfficeChat
            blocked={chatBlock(view)}
            say={say}
            history={chatHistory}
            guest={visitor ? VISITOR_ID : null}
            historyOpen={historyOpen}
            onToggleHistory={toggleHistory}
            me={view?.me.id ?? null}
            nameOf={nameOf}
            locale={locale}
            people={sorted}
            mentions={chatMentionsOf(view)}
          />
        </div>
        <aside className="flex max-h-[45%] shrink-0 flex-col gap-5 overflow-y-auto border-t border-border-default bg-surface-sunken p-4 md:max-h-none md:w-[320px] md:border-s md:border-t-0">
          <Tabs
            items={[
              { id: 'office', label: t('tabs.office') },
              { id: 'things', label: t('tabs.things') },
              { id: 'shop', label: t('tabs.shop') },
              { id: 'look', label: t('tabs.look') },
            ]}
            value={tab}
            onSelect={next => {
              setTab(next);
              setPreview(null);
              cancelArranging();
              cancelPlacing();
              if (next !== 'look') setLookDraft(null);
            }}
            label={t('tabs.label')}
            look="segmented"
            size="sm"
            fill
          />
          {music && (
            <MusicPlayer
              idle={tab === 'office'}
              onChoose={chooseSong}
            />
          )}
          {tab === 'look' ? (
            <LookPanel
              id={me ?? view?.me.id ?? ''}
              saved={readChoice(view?.look)}
              connected={connected}
              night={isDark}
              keepsLooks={keepsLooks(view)}
              admin={shop?.admin === true}
              newYear={theme === 'newyear'}
              draft={lookDraft}
              onDraft={setLookDraft}
              save={updateLook}
            />
          ) : placing ? (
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
          ) : arranging ? (
            <ArrangePanel
              handle={handle}
              slots={slots}
              selected={chosen}
              dirty={dirty}
              busy={arrangeBusy}
              error={arrangeError}
              own={ownNames}
              spare={spare}
              onTakeOff={slot => void askWhileArranging(() => equipItem(slot, null))}
              onPutOn={item => {
                const to = spotFor(item);
                if (!to) return;
                toChoose.current = to.slot;
                void askWhileArranging(() => equipItem(to.slot, item, to.place));
              }}
              onSave={() => void saveArranging()}
              onCancel={cancelArranging}
            />
          ) : tab === 'things' ? (
            <BelongingsPanel
              shop={shop}
              things={things}
              me={me}
              connected={connected}
              night={isDark}
              area={shopArea}
              onArea={setShopArea}
              equip={equipItem}
              spotFor={spotFor}
              onArrange={canArrange ? () => startArranging() : undefined}
              onPlace={startPlacing}
              putAway={id => placeRoomItem(id, null)}
              onShop={area => {
                setShopArea(area);
                setTab('shop');
              }}
            />
          ) : tab === 'shop' ? (
            <>
              <Tabs
                items={[
                  { id: 'wear', label: t('shopTabs.wear') },
                  { id: 'desk', label: t('shopTabs.desk') },
                  { id: 'room', label: t('shopTabs.room') },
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
                  onOwn={() => setTab('things')}
                />
              ) : (
                <ShopPanel
                  shop={shop}
                  connected={connected}
                  night={isDark}
                  locale={locale}
                  selected={preview}
                  onSelect={choosePreview}
                  color={previewColor}
                  onColor={setPreviewColor}
                  buy={buyItem}
                  equip={equipItem}
                  spot={spot}
                  onArrange={canArrange ? () => startArranging() : undefined}
                  area={shopArea}
                />
              )}
            </>
          ) : (
            <>
              {view && (
                <div className="space-y-2">
                  <div>
                    <StatusLine view={view} />
                    {/* Whoever wants to hide their status or leave the office looks for it here. */}
                    <button type="button" className="ms-2 mt-0.5 block rounded px-1.5 py-1 text-xs text-text-link hover:bg-surface-hover"
                      onClick={() => void openSettingsAt(Route.SETTINGS_INTEGRATIONS, { settingId: 'office' })}>
                      {t('settings.open')}
                    </button>
                  </div>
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
                          <span className={`min-w-0 flex-1 truncate ${person.you ? 'font-semibold text-text-primary' : ''}`}>{name}</span>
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
