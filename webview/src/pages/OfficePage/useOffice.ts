import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import type { OfficeView } from './officeTypes';
import { isCopy } from './room/deskKeys';
import type { DeskSpot } from './room/deskSpots';
import type { DeskPlace } from './room/places';
import type { SnowAction } from './room/snowman';
import type { BoardAction } from './room/whiteboard';

export interface OfficeChange {
  enabled?: boolean;
  /** An address of the user's own; `null` goes back to the built-in one. */
  url?: string | null;
  /** Whether a presence says the user is away and what their calendar holds. */
  shareStatus?: boolean;
  /** The user saw the notice. */
  informed?: boolean;
}

/** What the office server said to a purchase, a change of the desk or of the look. */
export interface ShopOutcome {
  view: OfficeView;
  /** The server's code when it said no: `notEnough`, `owned`, `unknownItem`, … */
  refused?: string;
}

export type FoosballRequest =
  | MessageType.START_OFFICE_FOOSBALL
  | MessageType.ACCEPT_OFFICE_FOOSBALL
  | MessageType.LEAVE_OFFICE_FOOSBALL;

export interface UseOffice {
  /** The core's view, or `null` until it answers. */
  view: OfficeView | null;
  /** Why the last read or change failed. */
  error: string | null;
  /** Change the office's settings; resolves to the new view, rejects with the reason. */
  update: (change: OfficeChange) => Promise<OfficeView>;
  /**
   * Buy an item for the user's tokens, a desk item into its slot or where `spot` says (a copy slot and a
   * place of the desk); rejects when the server could not be asked.
   */
  buy: (item: string, spot?: DeskSpot | null) => Promise<ShopOutcome>;
  /** Put an owned item on the desk (at `place`, when given), or with null take the slot's item off. */
  equip: (slot: string, item: string | null, place?: DeskPlace | null) => Promise<ShopOutcome>;
  /** Keep the user's look on the server, or with null go back to the automatic one. */
  updateLook: (look: Record<string, string> | null) => Promise<ShopOutcome>;
  /** Keep where the user put the things on their desk; an empty object puts them back in their standard places. */
  arrange: (arrangement: Record<string, { x: number; z: number; turn: number }>) => Promise<ShopOutcome>;
  /** Buy a thing for the office, standing at `place` in the lounge. */
  buyRoomItem: (item: string, place: { x: number; z: number; turn: number }) => Promise<ShopOutcome>;
  /** Stand a thing of the office at `place`, or with null put one of the user's own away. */
  placeRoomItem: (id: number, place: { x: number; z: number; turn: number } | null) => Promise<ShopOutcome>;
  /** Turn a lamp or the fireplace of the office on or off for everyone. */
  switchRoomItem: (id: number, on: boolean) => Promise<ShopOutcome>;
  /** Send `item`, a gift of the shop, to the person `to`, paid with the user's tokens. */
  sendGift: (to: string, item: string) => Promise<ShopOutcome>;
  /** Buy one coin, for the office's music box or its foosball table, with the user's tokens. */
  buyCoin: () => Promise<ShopOutcome>;
  /** Put a song of the music box on for the whole office, for one of the user's coins. */
  playSong: (song: string) => Promise<ShopOutcome>;
  /** Start a foosball match, say yes to one or leave one: `type` is one of the foosball requests, its answer names the match. */
  askFoosball: (type: FoosballRequest, payload: { table: number; to?: string } | { match: number }) => Promise<ShopOutcome>;
  /** Roll a snowball, move a snowman, put one on another or dress one up. */
  buildSnowman: (action: SnowAction) => Promise<ShopOutcome>;
  /** Write a note on a whiteboard, wipe one off or report one. */
  askBoard: (action: BoardAction) => Promise<ShopOutcome>;
}

function isView(value: unknown): value is OfficeView {
  return typeof value === 'object' && value !== null && 'me' in value && 'status' in value;
}

/**
 * The office as this window last had it. The session rail follows it all the time, so a page that
 * opens starts with everyone in the room instead of asking first.
 */
let known: OfficeView | null = null;

/** For tests: a window that has just opened. */
export function forgetOffice(): void {
  known = null;
}

/**
 * The office as the core has it: read once with `GET_OFFICE`, then kept current by
 * `OFFICE_CHANGED`. The page, its notice and the Settings rows each use it.
 */
export function useOffice(): UseOffice {
  const { send, subscribe, isConnected } = useBridge();
  const [view, showView] = useState<OfficeView | null>(known);
  const setView = useCallback((next: OfficeView) => {
    known = next;
    showView(next);
  }, []);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isConnected) return undefined;
    let live = true;
    send<unknown>(MessageType.GET_OFFICE).then(
      answer => {
        if (!live) return;
        if (isView(answer)) {
          setView(answer);
          setError(null);
        }
      },
      (reason: unknown) => {
        if (live) setError(reason instanceof Error ? reason.message : String(reason));
      },
    );
    const unsubscribe = subscribe(MessageType.OFFICE_CHANGED, message => {
      if (isView(message.payload)) setView(message.payload);
    });
    return () => {
      live = false;
      unsubscribe();
    };
  }, [isConnected, send, subscribe, setView]);

  const update = useCallback(async (change: OfficeChange) => {
    try {
      const answer = await send<unknown>(MessageType.UPDATE_OFFICE, { ...change });
      if (!isView(answer)) throw new Error('office');
      setView(answer);
      setError(null);
      return answer;
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : String(reason);
      setError(message);
      throw new Error(message, { cause: reason });
    }
  }, [send, setView]);

  const shop = useCallback(async (type: MessageType, payload: Record<string, unknown>): Promise<ShopOutcome> => {
    const answer = await send<unknown>(type, payload);
    if (!isView(answer)) throw new Error('office');
    setView(answer);
    const refused = (answer as { refused?: unknown }).refused;
    return { view: answer, refused: typeof refused === 'string' ? refused : undefined };
  }, [send, setView]);

  // A desk item goes into its slot unless `spot` says a copy of it or a place: only then are they sent,
  // so an office server that keeps one of each is asked as it always was.
  const buy = useCallback((item: string, spot?: DeskSpot | null) => shop(MessageType.BUY_OFFICE_ITEM, {
    item,
    ...(spot && (isCopy(spot.slot) || spot.place) ? { slot: spot.slot, ...(spot.place ? { place: spot.place } : {}) } : {}),
  }), [shop]);
  const equip = useCallback(
    (slot: string, item: string | null, place?: DeskPlace | null) =>
      shop(MessageType.EQUIP_OFFICE_ITEM, { slot, item, ...(place ? { place } : {}) }),
    [shop],
  );

  const updateLook = useCallback(
    (look: Record<string, string> | null) => shop(MessageType.UPDATE_OFFICE_LOOK, { look }),
    [shop],
  );

  const arrange = useCallback(
    (arrangement: Record<string, { x: number; z: number; turn: number }>) =>
      shop(MessageType.ARRANGE_OFFICE_DESK, { arrangement }),
    [shop],
  );

  const buyRoomItem = useCallback(
    (item: string, place: { x: number; z: number; turn: number }) => shop(MessageType.BUY_OFFICE_ROOM_ITEM, { item, place }),
    [shop],
  );
  const placeRoomItem = useCallback(
    (id: number, place: { x: number; z: number; turn: number } | null) => shop(MessageType.PLACE_OFFICE_ROOM_ITEM, { id, place }),
    [shop],
  );

  const switchRoomItem = useCallback(
    (id: number, on: boolean) => shop(MessageType.SWITCH_OFFICE_ROOM_ITEM, { id, on }),
    [shop],
  );

  const sendGift = useCallback(
    (to: string, item: string) => shop(MessageType.SEND_OFFICE_GIFT, { to, item }),
    [shop],
  );

  const buyCoin = useCallback(() => shop(MessageType.BUY_OFFICE_COIN, {}), [shop]);
  const playSong = useCallback((song: string) => shop(MessageType.PLAY_OFFICE_SONG, { song }), [shop]);

  const askFoosball = useCallback(
    (type: FoosballRequest, payload: { table: number; to?: string } | { match: number }) => shop(type, { ...payload }),
    [shop],
  );

  const buildSnowman = useCallback(
    (action: SnowAction) => shop(MessageType.BUILD_OFFICE_SNOWMAN, { ...action }),
    [shop],
  );

  const askBoard = useCallback(
    (action: BoardAction) => shop(MessageType.USE_OFFICE_BOARD, { ...action }),
    [shop],
  );

  return { view, error, update, buy, equip, updateLook, arrange, buyRoomItem, placeRoomItem, switchRoomItem, sendGift, buyCoin, playSong, askFoosball, buildSnowman, askBoard };
}
