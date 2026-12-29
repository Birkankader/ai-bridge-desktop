import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ArrowsPointingInIcon, BuildingOffice2Icon, ArrowUturnLeftIcon, ArrowUturnRightIcon, MoonIcon, SunIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { ICON_BUTTON_CLASS } from '@/components/Button';
import type { FoosballMatch } from './foosball/foosball';
import type { OfficePerson, OfficeTheme, OfficeVisitor, RoomThing } from './officeTypes';
import type { ArrangeHandle, ArrangeListener } from './room/arrange';
import type { OfficeGift } from './room/gifts';
import type { Play } from './room/music';
import type { Bowls } from './room/bowls';
import type { SnowAction, Snowman } from './room/snowman';
import type { Board } from './room/whiteboard';
import { OfficeScene, type PersonLabel, type PlaceHandle, type PlaceListener, type PlaceRequest, type RoomPick, type RoomWords, type VisitorTalk } from './room/OfficeScene';
import './office.css';

/** Arrange one person's desk in the room: the camera comes close and its things can be moved. */
export interface ArrangeRequest {
  /** Whose desk. */
  id: string;
  listener: ArrangeListener;
  /** The handle to move things with while arranging, null when it ended. */
  onHandle: (handle: ArrangeHandle | null) => void;
}

/** Place a thing in the lounge or among the desks: the camera turns to it and the thing follows a drag. */
export interface PlaceThingRequest {
  request: PlaceRequest;
  listener: PlaceListener;
  /** The handle to move it with while it is placed, null when placing ended. */
  onHandle: (handle: PlaceHandle | null) => void;
}

interface Props {
  people: readonly OfficePerson[];
  night: boolean;
  /** Shows the room by day while it shows the night, and the other way round; no button without it. */
  onToggleNight?: () => void;
  /** Draw still frames only. */
  still: boolean;
  label: (person: OfficePerson) => PersonLabel;
  /** The person whose desk the camera comes close to, or null for the whole room. */
  focus?: string | null;
  /** Told the scene once it is drawn, and null when it is gone (the page shows chat bubbles in it). */
  onScene?: (scene: OfficeScene | null) => void;
  /** While not null, that desk is arranged; a new object starts again. */
  arrange?: ArrangeRequest | null;
  /** How far the office server's clock is ahead of this computer's, in milliseconds: the room runs on it. */
  clockOffset?: number;
  /** The things bought for the office, as the server sent them. */
  roomThings?: readonly RoomThing[];
  /** Told of every click in the room: what was clicked, or null for nothing. */
  onPick?: (pick: RoomPick | null) => void;
  /** While not null, a thing is placed in the lounge or among the desks; a new object starts again. */
  placing?: PlaceThingRequest | null;
  /** The season the office server dresses the room for, null for none. */
  theme?: OfficeTheme | null;
  /** The office's visitor while one visits, null for none. */
  visitor?: OfficeVisitor | null;
  /** Told when the visitor reaches someone at their desk, once a stop. */
  onVisitorTalk?: (talk: VisitorTalk) => void;
  /** The gifts under way (the robot, the desk, the sips), null from a server without gifts. */
  gifts?: readonly OfficeGift[] | null;
  /** The bowls of the office's cats, null from a server that keeps none. */
  bowls?: Bowls | null;
  /** The snowmen the office server keeps at New Year, null from a server that keeps none. */
  snowmen?: readonly Snowman[] | null;
  /** The songs on the office's music box; null for an office without one. */
  music?: readonly Play[] | null;
  /** The matches at the office's foosball tables: whoever plays stands there. */
  foosball?: readonly FoosballMatch[];
  /** What is written on the whiteboards, null while nobody can write on them. */
  board?: Board | null;
  /** Told what the user does with the snow; without it nobody rolls a ball here. */
  onSnowman?: (action: SnowAction) => void;
  /** What stands at the foot instead of the hint while the user walks about; the camera follows them then. */
  walkBar?: ReactNode;
  /** The button that starts a walk, before the room's own. */
  walkButton?: ReactNode;
}

/**
 * What stands over the room until it is worth looking at: the office is still on its way, or its first
 * picture is. It goes with a short fade, so nobody sees an empty room fill up.
 */
export function OfficeCover({ away = false }: { away?: boolean }) {
  const { t } = useTranslation('office');
  return (
    <div className="office-cover absolute inset-0 flex items-center justify-center bg-surface-base" data-away={away || undefined}
      role={away ? undefined : 'status'} aria-hidden={away || undefined}>
      <span className="flex items-center gap-2.5 text-sm text-text-secondary">
        <BuildingOffice2Icon className="h-5 w-5 text-text-tertiary" aria-hidden="true" />
        {t('room.opening')}
      </span>
    </div>
  );
}

const NO_THINGS: readonly RoomThing[] = [];
const NO_MATCHES: readonly FoosballMatch[] = [];

/**
 * The room, drawn by {@link OfficeScene} into this box. The scene is made once and told about
 * each change; a computer that cannot draw WebGL gets a sentence instead, and the page lists
 * everyone beside it either way.
 */
export function OfficeRoom({
  people, night, onToggleNight, still, label, focus = null, onScene, arrange = null, clockOffset = 0, roomThings = NO_THINGS, onPick, placing = null,
  theme = null, visitor = null, gifts = null, music = null, onVisitorTalk, bowls = null, snowmen = null, board = null, foosball = NO_MATCHES, onSnowman,
  walkBar = null, walkButton = null,
}: Props) {
  const { t } = useTranslation('office');
  const box = useRef<HTMLDivElement>(null);
  const scene = useRef<OfficeScene | null>(null);
  const [failed, setFailed] = useState(false);
  // Until the first picture of the room is there: building it and its shaders takes a moment.
  const [drawn, setDrawn] = useState(false);
  // What the room's own boards say: the kitchen's name, and the days left to the new year.
  const words = useMemo((): RoomWords => ({
    kitchen: t('room.kitchen'),
    meow: t('cats.meow'),
    purr: t('cats.purr'),
    countdown: left => (left.kind === 'days' ? [t('countdown.to'), t('countdown.days', { count: left.days })]
      : left.kind === 'tonight' ? [t('countdown.eve'), t('countdown.tonight')]
        : [t('countdown.happy'), t('countdown.year', { year: left.year })]),
  }), [t]);
  // The scene is made once, with the options of the moment it is made.
  const optionsRef = useRef({ night, still, words });
  const onSceneRef = useRef(onScene);
  const onPickRef = useRef(onPick);
  const onTalkRef = useRef(onVisitorTalk);
  const onSnowmanRef = useRef(onSnowman);
  useEffect(() => {
    optionsRef.current = { night, still, words };
    onSceneRef.current = onScene;
    onPickRef.current = onPick;
    onTalkRef.current = onVisitorTalk;
    onSnowmanRef.current = onSnowman;
  });
  const canBuild = onSnowman !== undefined;

  useEffect(() => {
    const element = box.current;
    if (!element) return undefined;
    try {
      scene.current = new OfficeScene(element, optionsRef.current);
      scene.current.onDrawn = () => setDrawn(true);
      scene.current.onPick = pick => onPickRef.current?.(pick);
      scene.current.onVisitorTalk = talk => onTalkRef.current?.(talk);
      onSceneRef.current?.(scene.current);
    } catch (error) {
      console.warn('[office] the room could not be drawn', error);
      setFailed(true);
      return undefined;
    }
    return () => {
      onSceneRef.current?.(null);
      scene.current?.dispose();
      scene.current = null;
    };
  }, []);

  useEffect(() => {
    scene.current?.setOptions({ night, still, words });
  }, [night, still, words]);

  // The clock first, so the people are placed at the server's moment.
  useEffect(() => {
    scene.current?.setClock(clockOffset);
  }, [clockOffset]);

  // The season before the people, so their figures are made dressed for it.
  useEffect(() => {
    scene.current?.setSeason(theme);
  }, [theme]);

  useEffect(() => {
    scene.current?.setPeople(people, label);
  }, [people, label]);

  useEffect(() => {
    scene.current?.setRoomThings(roomThings);
  }, [roomThings]);

  useEffect(() => {
    scene.current?.setVisitor(visitor);
  }, [visitor]);

  useEffect(() => {
    scene.current?.setGifts(gifts);
  }, [gifts]);

  useEffect(() => {
    scene.current?.setMusic(music);
  }, [music]);

  useEffect(() => {
    scene.current?.setFoosball(foosball);
  }, [foosball, roomThings]);
  useEffect(() => {
    scene.current?.setBowls(bowls);
  }, [bowls]);
  useEffect(() => {
    scene.current?.setSnowmen(snowmen);
  }, [snowmen]);
  useEffect(() => {
    scene.current?.setBoard(board);
  }, [board]);

  useEffect(() => {
    if (scene.current) scene.current.onSnowman = canBuild ? action => onSnowmanRef.current?.(action) : null;
  }, [canBuild]);

  useEffect(() => {
    scene.current?.focus(focus);
  }, [focus]);

  useEffect(() => {
    const current = scene.current;
    if (!arrange || !current) return undefined;
    arrange.onHandle(current.arrange(arrange.id, arrange.listener));
    return () => {
      scene.current?.stopArranging();
      arrange.onHandle(null);
    };
  }, [arrange]);

  useEffect(() => {
    const current = scene.current;
    if (!placing || !current) return undefined;
    placing.onHandle(current.placeThing(placing.request, placing.listener));
    return () => {
      scene.current?.stopPlacing();
      placing.onHandle(null);
    };
  }, [placing]);

  return (
    <div className="relative h-full min-h-0 w-full overflow-hidden">
      {/* Isolated: the name tags carry z-indexes of their own, which must stay under the cards. */}
      <div ref={box} className="office-room absolute inset-0 isolate" role="img" aria-label={t('room.label')} />
      {!failed && <OfficeCover away={drawn} />}
      {failed ? (
        <p className="absolute inset-0 flex items-center justify-center px-8 text-center text-sm text-text-secondary">
          {t('room.noWebgl')}
        </p>
      ) : (
        <div className="pointer-events-none absolute bottom-3 start-3 end-3 flex items-end justify-between gap-2">
          {/* Two lines at most, so it stays under the chat bar (OfficeChat keeps above two lines of it). */}
          {walkBar ?? <span className="line-clamp-2 min-w-0 rounded-[14px] bg-surface-overlay/80 px-2.5 py-1 text-xs text-text-tertiary shadow-token-sm backdrop-blur-sm">
            {placing ? t('place.roomHint') : arrange ? t('arrange.roomHint') : theme === 'newyear' && snowmen !== null && canBuild ? t('snow.hint') : t(music === null ? 'room.hint' : 'room.hintMusic')}
          </span>}
          <div className="pointer-events-auto flex shrink-0 items-center gap-1">
            {walkButton}
            {onToggleNight && (
              <button
                type="button"
                className={`${ICON_BUTTON_CLASS} bg-surface-overlay/80 shadow-token-sm backdrop-blur-sm`}
                onClick={onToggleNight}
                title={night ? t('room.toDay') : t('room.toNight')}
                aria-label={night ? t('room.toDay') : t('room.toNight')}
                data-office-light={night ? 'night' : 'day'}
              >
                {night
                  ? <SunIcon className="h-4 w-4" aria-hidden="true" />
                  : <MoonIcon className="h-4 w-4" aria-hidden="true" />}
              </button>
            )}
            {walkBar === null && <><button
              type="button"
              className={`${ICON_BUTTON_CLASS} bg-surface-overlay/80 shadow-token-sm backdrop-blur-sm`}
              onClick={() => scene.current?.turn(-1)}
              title={t('room.turnLeft')}
              aria-label={t('room.turnLeft')}
            >
              <ArrowUturnLeftIcon className="h-4 w-4" aria-hidden="true" />
            </button>
            <button
              type="button"
              className={`${ICON_BUTTON_CLASS} bg-surface-overlay/80 shadow-token-sm backdrop-blur-sm`}
              onClick={() => scene.current?.turn(1)}
              title={t('room.turnRight')}
              aria-label={t('room.turnRight')}
            >
              <ArrowUturnRightIcon className="h-4 w-4" aria-hidden="true" />
            </button>
            <button
              type="button"
              className={`${ICON_BUTTON_CLASS} bg-surface-overlay/80 shadow-token-sm backdrop-blur-sm`}
              onClick={() => scene.current?.resetView()}
              title={t('room.reset')}
              aria-label={t('room.reset')}
            >
              <ArrowsPointingInIcon className="h-4 w-4" aria-hidden="true" />
            </button></>}
          </div>
        </div>
      )}
    </div>
  );
}
