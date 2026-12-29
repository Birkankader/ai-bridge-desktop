import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { CSS2DObject, CSS2DRenderer } from 'three/examples/jsm/renderers/CSS2DRenderer.js';
import { awayFromDesk, poseOf, shownState, staysSeated, type OfficePerson, type OfficeVisitor, type RoomThing, type ShownState } from '../officeTypes';
import { sideOf, type FoosballMatch } from '../foosball/foosball';
import { readFrame } from '../foosball/sim';
import { actOf, actPhase, actStart, actWalk, followAct, isActKind, lookOfAct, type ActKind, type ActTargets, type Interaction } from './acts';
import { BOWL_GAP, BOWLS, bowlSpot, bowlTarget, levelAt as bowlLevelAt, matSpot, type BowlId, type Bowls } from './bowls';
import { Bubbles } from './bubbles';
import { buildBowls, buildCat, type BowlSet, type CatFigure } from './catFigure';
import { catPose, CATS, catSlot, catSpots, catStop, NATURES, type CatId, type CatSpot, type CatStop } from './cats';
import { DeskArranger, type ArrangeHandle, type ArrangeListener } from './arrange';
import { buildCharacter, SEAT_HEIGHT, type Character, type Treat } from './character';
import { buildGiftModel, buildHeldModel, HELD, HELD_SCALE, type GiftModel } from './giftModels';
import {
  giftsKey,
  giftTimes,
  giftWhere,
  HELD_FROM,
  HELD_UNTIL,
  levelAt,
  MOUTH_UNTIL,
  robotAt,
  robotDock,
  robotWay,
  sipAt,
  sipsOf,
  takenAt,
  treatOf,
  wayLength,
  type GiftItem,
  type GiftTimes,
  type OfficeGift,
} from './gifts';
import { boughtParts, buildDesk, deskKey, footprintOf, type Desk } from './desk';
import { buildBoards, buildPanelling, buildPendant, buildStringLights } from './dressing';
import { playSpot } from './foosballSpot';
import { layoutFor, PAIRS_PER_DESK, seatNumbers, SEAT_WIDTH, SIDE_DEPTH, type Layout } from './layout';
import { dressed, hashId, lookKey, lookOf, type Look } from './look';
import { gardenOf, groundAt, SNOW_LEVEL, WALL_THICKNESS, type Garden } from './garden';
import { buildJukebox, type Jukebox } from './jukebox';
import { buildKitchen, buildKitchenMat, buildKitchenWall, ORDER_SPOT } from './kitchen';
import { clampRoomPlace, LOUNGE_DEPTH, LOUNGE_WIDTH, loungePoint, windowsOf, type RoomPlace } from './lounge';
import { blobTexture, DAY, Geometries, Materials, NIGHT, type RoomPalette } from './materials';
import { coverOf, fitsLounge, isOfficePlace, officeFloorOf, placeAt, pointOf, reachesPast, settleLounge, settleOffice, type OfficeFloor } from './officeFloor';
import { onFootprint, turnedFootprint, TURN_STEP as THING_TURN, type Footprint } from './places';
import { playingAt, type Play } from './music';
import { buildDock, buildRobot, type Robot } from './robot';
import { buildRoomItem, canSwitch, canWater, liesFlat, roomItemSlot, type RoomItemContext, type RoomPart } from './roomItems';
import { type Box, type Roamer, type RoamFloor, type RoamPose } from './roam';
import { Roaming, type RoamHost, type RoamRefusal, type RoamState } from './Roaming';
import type { OutsideView } from './chase';
import { ITEM_BASES, LIGHT_IT, ruleOf, WRITE_ON, WRITE_SIDES, type Emote, type UsePlace, type UseRule } from './uses';
import { notesOn, WHITEBOARD, type Board, type BoardSide } from './whiteboard';
import {
  buildBlob,
  buildBookshelf,
  buildChair,
  buildClock,
  buildCooler,
  buildDeskFrame,
  buildDeskTop,
  buildPlant,
  buildPoster,
  buildRug,
  buildScreens,
  buildSeatStand,
  buildWindow,
  DESK_HEIGHT,
  type Clock,
  type Screens,
} from './props';
import {
  buildGarden, buildGarland, buildPresents, buildSign, buildSnow, buildTree, countdownAt, TREE_REACH, type Countdown, type CountdownSign, type Season, type Snow,
} from './season';
import { SeeThrough } from './seeThrough';
import { SnowField } from './snowField';
import type { SnowAction, Snowman } from './snowman';
import { closestZoom, focusZoom, nearestAngle, VIEW_AZIMUTH, VIEW_ELEVATION, viewBasis, viewDirection, wallFacesViewer } from './view';
import { visitArrival, VISITOR_ID, visitorLook, visitorPose, visitSlot, visitSpots, visitStop, visitTalks, type VisitSpot } from './visitor';
import {
  buildWalk,
  createFollower,
  floorPlan,
  jukeboxSpot,
  KITCHEN,
  kitchenOf,
  follow,
  homeOf,
  JOIN_GRACE,
  placeFigure,
  recallWalk,
  settle,
  walkAt,
  type Bounds,
  type FloorPlan,
  type Follower,
  type Home,
  type Point,
  type Walk,
} from './wander';
import { newYearWear, wearKey, type Wear } from './wear';

/**
 * The office room: a small diorama seen from above at an angle, one desk seat per person, drawn
 * with Three.js. The page owns the data; this class only draws it. It draws at most 30 frames a
 * second, none while the page is hidden or off screen, and a single still frame in `still` mode.
 * Everyone sits at the seat the office server gave them, and every figure moves by the server's
 * clock ({@link OfficeScene.setClock}), so every computer shows the same room at the same moment.
 * A click on a window, the water cooler, a plant, a thing in the lounge or one on the user's own desk is told to the page
 * ({@link OfficeScene.onPick}); what someone asked to do there ({@link OfficeScene.interact}) walks
 * their figure there and back. The things bought for the office stand in the lounge beside the desks,
 * drawn only while something stands there or is being placed, or among the desks
 * ({@link OfficeScene.setRoomThings}). The office server may dress the room for a season
 * ({@link OfficeScene.setSeason}) and send a visitor who walks the aisles ({@link OfficeScene.setVisitor}).
 * A click on a person is told to the page as well, for the gifts one can send them; the office's robot
 * takes each gift off the kitchen's counter and brings it to its desk, the person drinks or eats it, and
 * the robot takes the empties back to the kitchen ({@link OfficeScene.setGifts}). In an office with a music box one stands by the left wall and shows
 * whether a song plays ({@link OfficeScene.setMusic}); the page plays the song. The user can also get up
 * and walk about freely, carry the office's things and use whatever stands there, seen from behind their
 * figure ({@link OfficeScene.startRoaming}, Roaming.ts), and sees everyone else who does.
 */

export interface SceneOptions {
  night: boolean;
  /** Draw still frames only: reduced motion or low-resource mode. */
  still: boolean;
  /** What is written in the room, in the app's language; a new object writes it again. */
  words: RoomWords;
}

/** What is written in the room. */
export interface RoomWords {
  /** On the board over the kitchen. */
  kitchen: string;
  /** On the sign that counts the days to the new year: a small line and a big one under it. */
  countdown: (left: Countdown) => readonly [string, string];
  /** What a cat says by an empty bowl, and when it is stroked. */
  meow: string;
  purr: string;
}

export interface PersonLabel {
  name: string;
  /** Read out and shown on hover: the state in words. */
  title: string;
  /** A few words after the name: what keeps the person from their desk, and until when. */
  note?: string;
}

/** The office's visitor stopped behind someone at their desk and says a word of encouragement to them. */
export interface VisitorTalk {
  /** The person whose chair the visitor stands behind. */
  person: OfficePerson;
  /** Which stop of the visit it is, from 0, and when the visitor got there, in ms on the server's clock. */
  slot: number;
  at: number;
}

/** Something in the room that was clicked: a place to do something at, or a thing in the lounge. */
export interface RoomPick {
  /**
   * `window.<n>`, `cooler`, `jukebox`, `plant.back`, `plant.front`, `shelf`, `clock`, `poster`, `tree`,
   * `kitchen`, `dock`, `item.<id>`, `person.<id>`, `snowman.<id>` or `desk.<slot>`.
   */
  target: string;
  /** What a figure can do there; null for a thing in the lounge that is not a plant, and for the music box. */
  act: ActKind | null;
  /** The thing in the lounge that was clicked, if one was. */
  thing: RoomThing | null;
  /** The person whose figure was clicked (`person.<id>`), if one was. */
  person?: OfficePerson | null;
  /** The thing on the user's own desk that was clicked (`desk.<slot>`), if one was: its slot and the item in it. */
  desk?: { slot: string; item: string } | null;
  /** The snowman that was clicked or held (`snowman.<id>`), if one was. */
  snowman?: Snowman | null;
  /** The user's figure walked up to it: it opens at once, with no menu between. */
  walked?: boolean;
  /** The face of a whiteboard that was clicked or walked up to. */
  side?: BoardSide;
  /** Where it was clicked, in viewport pixels as the pointer event reports them. */
  x: number;
  y: number;
}

/** A thing to stand in the lounge or among the desks: one about to be bought, or one already bought and moved. */
export interface PlaceRequest {
  /** The catalog's id. */
  item: string;
  /** The thing's own id when it was bought already. */
  id?: number;
  /** Where it stands now, if anywhere. */
  place?: RoomPlace | null;
}

/** What the page hears while a thing is placed. */
export interface PlaceListener {
  /** Where it would stand now. */
  change?(place: RoomPlace): void;
  /** Placing ended on its own. */
  end?(): void;
}

/** What the page asks of the thing being placed. */
export interface PlaceHandle {
  /** Where it would stand now. */
  place(): RoomPlace;
  /** Turns it by `by` radians; positive is anticlockwise seen from above. */
  turn(by: number): void;
  /** Moves it by `right` and `up` as the screen shows them, in metres of floor. */
  move(right: number, up: number): void;
  /** Where it stands now: among the desks or in the lounge. */
  floor(): 'office' | 'lounge';
  /** Moves it to a free spot among the desks, or in the lounge. */
  toFloor(floor: 'office' | 'lounge'): void;
}

/** What the page hears while the user walks about (Roaming.ts). */
export interface RoamListener {
  /** What is in reach, in hand or being done changed. */
  change(state: RoamState): void;
  /** The figure went back to its desk: the user, the page or ten quiet minutes ended the walk. */
  end(): void;
  /** Something the user walked for did not work out. */
  refuse(why: RoamRefusal): void;
  /** The user put a thing down there: the page asks the server, and says once it answered. */
  put(id: number, place: RoomPlace): Promise<unknown>;
  /** The user turned a lamp or the fire on or off, the same way. */
  toggle(id: number, on: boolean): Promise<unknown>;
}

/** Something that can be clicked, with what it is. */
interface Pickable {
  object: THREE.Object3D;
  target: string;
  /** The thing's own id, for a thing in the lounge. */
  thing?: number;
  /** For a thing on the user's own desk, its slot and the item in it. */
  desk?: { slot: string; item: string };
}

/** A thing drawn in the lounge or among the desks, and what to let go of when it goes. */
interface DrawnThing {
  item: string;
  object: THREE.Object3D;
  part: RoomPart;
  materials: THREE.Material[];
  footprint: Footprint;
  /** Where it stands as drawn: among the desks, the free spot nearest the server's place. */
  place: RoomPlace;
  /** The server's place, which decides whether the room needs the lounge or the floor in front. */
  kept: RoomPlace;
  /** How high it is, for what is written over it. */
  height: number;
  /** In someone's hands: it stands nowhere. */
  carried: boolean;
}

/** The office's visitor as drawn: who, the figure walking the aisles, its name, and its stops. */
interface VisitorFigure {
  info: OfficeVisitor;
  character: Character;
  labelObject: CSS2DObject;
  /** The spots worth a stop, for the plan they were made for. */
  spots: VisitSpot[];
  plan: FloorPlan | null;
  /**
   * The spot of each stop as this computer first worked it out, by who was at their desk then: a stop
   * keeps its spot when someone comes or goes during it, so the visitor never jumps.
   */
  stops: Map<number, VisitSpot | null>;
  /** Looks every second whether the visitor has reached someone to say a word to. */
  timer: ReturnType<typeof setInterval>;
}

/** One gift as drawn: its robot, the gift on the tray or the desk, and what a sip lifts in the hand. */
interface DrawnGift {
  gift: OfficeGift;
  key: string;
  item: GiftItem;
  robot: Robot;
  model: GiftModel;
  held: GiftModel;
  /** The figure the lifted part was put in: a figure built again gets it again. */
  heldIn: Character | null;
  /** The robot's way and the gift's moments, for the plan and chair they were made for. */
  plan: FloorPlan | null;
  home: Home | null;
  way: Point[];
  times: GiftTimes | null;
  sips: number[];
  /** Which way the robot faces at the desk, and how far its tray goes out to the gift's place. */
  face: number;
  distance: number;
}

/** What someone asked to do, as this computer shows it. */
interface SceneAct {
  interaction: Interaction;
  kind: ActKind;
  /** When the person gets up for it, seconds on the server's clock. */
  start: number;
  /** When this computer heard of it, on the same clock. */
  heard: number;
  /** The walk, for the plan, chair and targets it was built with. */
  walk: Walk | null;
  plan: FloorPlan | null;
  home: Home | null;
  targets: ActTargets | null;
  shown: boolean;
  /** Heard of too late to show without the figure jumping. */
  skipped: boolean;
}

/** Someone at the foosball table, as this computer shows it: the walk there, and back once the match is over. */
interface Player {
  match: FoosballMatch;
  walk: Walk | null;
  plan: FloorPlan | null;
  home: Home | null;
  targets: ActTargets | null;
  /** When they got up, seconds on the server's clock; null until their figure is first placed. */
  start: number | null;
  over: boolean;
}

/** The thing being placed in the lounge. */
interface Placing {
  request: PlaceRequest;
  listener: PlaceListener;
  object: THREE.Group;
  part: RoomPart;
  materials: THREE.Material[];
  footprint: Footprint;
  place: RoomPlace;
  /** Where it was last put, before it settled: past a wall, the room grows to have it there. Null until it is put. */
  wanted: RoomPlace | null;
  drag: { pointer: number; dx: number; dz: number } | null;
  /** The room grew or shrank during a drag: it is framed again when the drag ends, not under the pointer. */
  reframe: boolean;
  wheel: number;
  /** The angle the room was seen from before. */
  azimuth: number;
}

interface Seated {
  person: OfficePerson;
  group: THREE.Group;
  character: Character;
  look: Look;
  seed: number;
  desk: Desk;
  /** What the desk was built with, so it is built again only when that changes. */
  deskKey: string;
  /** What the figure was built with, the same way. */
  lookKey: string;
  label: HTMLDivElement;
  labelName: HTMLSpanElement;
  labelNote: HTMLSpanElement;
  labelObject: CSS2DObject;
  /** Where the label hangs while the chair stands empty: over it, where the head would be. */
  chairAnchor: THREE.Object3D;
  /** The chair and the way out of it; while around, the person now and then walks the aisles. */
  home: Home;
  follower: Follower;
  /**
   * When this computer saw the person become idle (seconds on the server's clock), for a person whose
   * `since` it does not have; with one, their walks follow `since`, as on every other computer.
   */
  idleSeen: number;
}

const WALL_HEIGHT = 2.6;
const MARGIN_SIDE = 1.6;
const MARGIN_BACK = 1.7;
const MARGIN_FRONT = 1.1;
/**
 * The floor added in front of the last row while something for the office stands among the desks or
 * one is being placed: room for a sofa or a table, where the walkways leave none.
 */
const FRONT_ROOM = 1.8;
const FLOOR_THICKNESS = 0.32;
/** Where the chair stands from the desk top's middle, in the seat's own frame. */
const SITTER_Z = SIDE_DEPTH / 2 + 0.34;
/** Where a gift stands on the desk, in the seat's own frame: right of the keyboard, near the edge. */
const GIFT_SPOT = { x: 0.38, z: 0.34 };
/** How a gift is turned there, so a cup's handle points to the hand. */
const GIFT_TURN = -0.6;
const FRAME_MS = 1000 / 30;
/** While the user walks about, a frame as often as most screens show one. */
const ROAM_FRAME_MS = 1000 / 60;
/** A frame this long after the last one (the page was hidden) places every figure afresh. */
const REJOIN_SECONDS = 1;
/** One press of a turn button turns the view this far around the room. */
const TURN_STEP = Math.PI / 4;
/** While arranging, the desk is seen from its owner's side, from this high above it. */
const ARRANGE_ELEVATION = THREE.MathUtils.degToRad(52);
const CAMERA_DISTANCE = 60;
/** While arranging, the desk top and what stands on it (this high) fill this share of the view. */
const ARRANGE_FILL = 0.8;
const ARRANGE_HEIGHT = 0.55;
/**
 * And stand this share of the view's height above its middle, so more of the room's foot stays clear
 * for what is laid over it there.
 */
const ARRANGE_RAISE = 0.04;
/** A press that moves less than this many pixels and lets go within this many ms is a click. */
const CLICK_SLOP = 6;
const CLICK_MS = 700;
/** Held still this long on the garden's snow, a press starts rolling a ball; on a snowman, it opens its menu. */
const HOLD_ROLL_MS = 280;
const HOLD_MENU_MS = 550;

/** A press on the snow (held, it rolls a ball) or on a snowman (dragged, it moves; held, its menu opens). */
interface SnowPress {
  kind: 'roll' | 'snowman';
  pointer: number;
  /** Where it was pressed, in viewport pixels, and the snow under it in the room's coordinates. */
  x: number;
  y: number;
  point: Point;
  /** The snowman pressed, 0 for the snow. */
  id: number;
  timer: number;
  moved: boolean;
  /** Its menu opened while it was held. */
  menu: boolean;
}
/** How much wheel turns the thing being placed by one step: one notch of a mouse wheel. */
const WHEEL_NOTCH = 60;
/** How high what belongs to the room reaches, for what is written over it. */
const PROMPT_HEIGHTS: Readonly<Record<string, number>> = {
  window: 1.75, clock: 1.8, poster: 1.7, shelf: 1.8, cooler: 1.2, plant: 1.5, tree: 1.8, dock: 0.55, bowl: 0.3, kitchen: 1.25, jukebox: 1.55, person: 1.45, home: 1.1,
};
/** How far the view goes past the walls at New Year, so the garden shows. */
const GARDEN_SEEN = 1.4;
/** Behind the room at New Year by day: a winter sky the snow shows against. */
const WINTER_SKY = '#cddbee';
/** Where the New Year tree stands, from the front corner on the right. */
const TREE_OFF = 0.46;
/** Seconds an act is kept after it was taken when its walk cannot be built. */
const ACT_KEEP = 120;
/** Seconds from the start of a foosball match to its players getting up, and the longest one stands there. */
const PLAY_DELAY = 0.8;
const PLAY_MOST = 3600;

export class OfficeScene {
  private readonly container: HTMLElement;
  private readonly renderer: THREE.WebGLRenderer;
  private readonly labels: CSS2DRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 200);
  private readonly controls: OrbitControls;
  private readonly materials = new Materials();
  private readonly geometries = new Geometries();
  private readonly blob = blobTexture();
  private screens: Screens = buildScreens();
  private palette: RoomPalette;
  private still: boolean;
  private room = new THREE.Group();
  private people = new THREE.Group();
  private seated = new Map<string, Seated>();
  /** Who sits where, as `id@seat`, sorted by id: the room is seated anew only when it changes. */
  private order: string[] = [];
  /** How far the office server's clock is ahead of this computer's, in milliseconds. */
  private clockOffset = 0;
  /** The moment of the last frame, on the server's clock. */
  private lastNow = 0;
  private layout: Layout = layoutFor(0);
  /** The aisles of {@link layout}, where people who are around walk. */
  private plan: FloorPlan = floorPlan(this.layout, this.floorBounds(this.layout));
  private clock: Clock | null = null;
  private marker: THREE.Group | null = null;
  private readonly lights = new THREE.Group();
  private sun: THREE.DirectionalLight | null = null;
  private readonly timer = new THREE.Timer();
  /** What people said in the office's chat, over their figures. */
  private readonly bubbles: Bubbles;
  private frame = 0;
  private lastDraw = 0;
  private visible = true;
  private onScreen = true;
  /** Told once, when the room has been drawn for the first time with what it was given. */
  onDrawn: (() => void) | null = null;
  private dirty = true;
  private fitted = false;
  /** Where the camera looks from now: the angle about the vertical and the one above the floor. */
  private azimuth = VIEW_AZIMUTH;
  private elevation = VIEW_ELEVATION;
  /** Where those angles are going while a turn glides. */
  private turnGoal: { azimuth: number; elevation: number } | null = null;
  /** True while the user's own drag, wheel or pinch moves the camera. */
  private handling = false;
  /** The room's walls, each with the way it faces out: a wall between the camera and the room is left out. */
  private walls: { group: THREE.Group; out: THREE.Vector3; at: THREE.Vector3 }[] = [];
  /** What the desk being arranged stands on while the rest of the room is left out: legs, a soft shadow, a light. */
  private stage: { group: THREE.Group; shadow: THREE.Mesh } | null = null;
  /** The seat the camera is asked to look at, and where it is going. */
  private focusId: string | null = null;
  private focusGoal: { target: THREE.Vector3; zoom: number } | null = null;
  /** The desk being arranged: whose, the seat and desk it was last attached to, and its controller. */
  private arranging: {
    id: string;
    frame: THREE.Object3D;
    desk: Desk;
    arranger: DeskArranger;
    listener: ArrangeListener;
    /** The angle the room was seen from before, to turn back to. */
    azimuth: number;
  } | null = null;
  /** The things bought for the office, as the server sent them, and those drawn in the lounge. */
  private things: RoomThing[] = [];
  private readonly lounge = new THREE.Group();
  private readonly drawnThings = new Map<number, DrawnThing>();
  /** The outline of each kind of thing once it was drawn, for a figure to keep off it. */
  private readonly thingFootprints = new Map<string, Footprint>();
  /** Whether the lounge is drawn: something stands in it, or something is being placed. */
  private loungeShown = false;
  /** Whether the room has the floor in front of the last row for the office's things (FRONT_ROOM). */
  private frontRoom = false;
  /** What can be clicked: the room's own (windows, cooler, plants) and the things in the lounge. */
  private roomPickables: Pickable[] = [];
  /** Draws see-through what stands between the camera and the user's figure as it walks about. */
  private readonly seeThrough = new SeeThrough();
  private pickables: Pickable[] = [];
  private readonly raycaster = new THREE.Raycaster();
  /** Whose figure or desk the pointer is on: their name shows. */
  private pointedAt: string | null = null;
  private press: { x: number; y: number; at: number; pointer: number } | null = null;
  /** Told of every click in the room: what was clicked, or null for nothing. */
  onPick: ((pick: RoomPick | null) => void) | null = null;
  /** Told when the visitor reaches someone at their desk, once a stop: the page says the word. */
  onVisitorTalk: ((talk: VisitorTalk) => void) | null = null;
  /** The stops of the visit at which the visitor said their word, so a figure built again says nothing twice. */
  private visitorSaid: { since: number; slots: Set<number> } | null = null;
  /** Per person, what they asked to do, by when they get up for it. */
  private readonly acts = new Map<string, SceneAct[]>();
  /** The cats' bowls as the server keeps them (null for none), their models, and since when each is full as shown here. */
  private bowls: Bowls | null = null;
  private bowlSet: BowlSet | null = null;
  private readonly filled: Record<BowlId, { at: number | null; heard: number; full: number | null }> = {
    food: { at: null, heard: 0, full: null }, water: { at: null, heard: 0, full: null },
  };
  /** The cats, and where each goes in the slots it was seen in; the spots of the room as it is, made again when it changes. */
  private readonly cats = new Map<CatId, { figure: CatFigure; stops: Map<number, CatStop | null>; meowed: number }>();
  private readonly catGroup = new THREE.Group();
  private catGround: { plan: FloorPlan; mat: Point; spots: CatSpot[] } | null = null;
  /** What there is to do something at, made again when the room or the lounge changes. */
  private targets: ActTargets | null = null;
  private placing: Placing | null = null;
  /** The desks' floor as a thing for the office sees it, for the plan it was made for. */
  private officeFloorFor: { plan: FloorPlan; floor: OfficeFloor } | null = null;
  /** The season the room is dressed for (the office server's theme), and what it adds to the room. */
  private season: Season | null = null;
  private snow: Snow | null = null;
  /** The snow round the building the snowmen stand on. */
  private garden: Garden | null = null;
  /** Under the tree: a present for everyone in the room, in the colour of their shirt, and what they were wrapped for. */
  private presents: { group: THREE.Group; materials: THREE.Material[]; key: string } | null = null;
  /** The sign that counts the days, and what it says now. */
  private sign: { sign: CountdownSign; key: string } | null = null;
  private words: RoomWords;
  /** What of the room itself moves by the server's clock: the windows, the kitchen's steam, the season's lights. */
  private lively: { update(clock: number): void }[] = [];
  /** The materials only the room as it stands uses. */
  private roomMaterials: THREE.Material[] = [];
  /** The snowmen the server keeps, null from a server that keeps none: then nobody rolls a ball. */
  private snowmen: Snowman[] | null = null;
  /** The snowmen in the garden, while the room is dressed for New Year. */
  private snowField: SnowField | null = null;
  /** What is written on the whiteboards; null while nobody can write. */
  private board: Board | null = null;
  private snowPress: SnowPress | null = null;
  /** The ball being rolled: by which pointer, and since when (`performance.now()`). */
  private rolling: { pointer: number; started: number } | null = null;
  /** Told what the user did with the snow, for the page to ask the server. */
  onSnowman: ((action: SnowAction) => void) | null = null;
  /** The office's visitor while one visits. */
  private visitor: VisitorFigure | null = null;
  private readonly visitorGroup = new THREE.Group();
  /** The gifts under way as the server sent them, null from a server without gifts, and what is drawn of each. */
  private gifts: OfficeGift[] | null = null;
  private readonly drawnGifts = new Map<number, DrawnGift>();
  /** The robots out with a gift, the robot's dock and the robot waiting on it. */
  private readonly robots = new THREE.Group();
  private dock: { pad: THREE.Group; robot: Robot } | null = null;
  /** The songs on the office's music box, null from a server without one, and the box while it stands. */
  private music: readonly Play[] | null = null;
  private jukebox: Jukebox | null = null;
  /** The matches on the office's foosball tables, and per person who plays, their figure at it. */
  private foosball: readonly FoosballMatch[] = [];
  private readonly players = new Map<string, Player>();
  /** Per person, the gift on their desk this frame, for their figure. */
  private readonly treats = new Map<string, Treat>();
  /**
   * The people with a gift on their desk this frame, from the moment the robot sets it down until it
   * takes the empties: they stay in their chair, and one up and walking comes back to it.
   */
  private readonly giftSeats = new Set<string>();
  /** Everyone who walks about freely, the user included, and what the page hears of the user's walk. */
  private readonly roaming: Roaming;
  private roamListener: RoamListener | null = null;
  /** Whether everyone may carry the office's things, as the server says; else only who bought them. */
  private carryAll = false;
  /** What a free walk keeps off and what there is to use in the room as drawn, made again when it changes. */
  private roamRoom: { floor: RoamFloor; places: UsePlace[] } | null = null;
  /** Things the user just put down or turned on or off, as they left them, until the server's word is in. */
  private readonly left = new Map<number, { place?: RoomPlace; off?: boolean }>();
  /** What the page writes over what is in reach of the user's figure. */
  private readonly prompt: CSS2DObject;
  private roamPress: { x: number; y: number; pointer: number; button: number; moved: boolean } | null = null;
  private disposed = false;
  private readonly resizeObserver: ResizeObserver;
  private readonly intersectionObserver: IntersectionObserver | null;
  private readonly onVisibility = () => {
    this.visible = document.visibilityState !== 'hidden';
    this.schedule();
  };

  constructor(container: HTMLElement, options: SceneOptions) {
    this.container = container;
    this.palette = options.night ? NIGHT : DAY;
    this.still = options.still;
    this.words = options.words;
    this.bubbles = new Bubbles(() => this.schedule(true), this.still, () => this.showNames());
    this.roaming = new Roaming(this.roamHost());
    this.roaming.nowOf = () => this.now();
    const prompt = document.createElement('div');
    prompt.className = 'office-prompt';
    prompt.setAttribute('aria-hidden', 'true');
    this.prompt = new CSS2DObject(prompt);
    this.prompt.center.set(0.5, 1);
    this.prompt.visible = false;
    this.scene.add(this.prompt);

    this.renderer = new THREE.WebGLRenderer({ antialias: true, alpha: false, powerPreference: 'low-power' });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.renderer.toneMapping = THREE.NeutralToneMapping;
    this.renderer.toneMappingExposure = 1;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    this.renderer.domElement.className = 'office-room-canvas';
    container.appendChild(this.renderer.domElement);

    this.labels = new CSS2DRenderer();
    this.labels.domElement.className = 'office-room-labels';
    container.appendChild(this.labels.domElement);

    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    // Turning goes only around the vertical: `placeCamera` holds the height of the view.
    this.controls.enableRotate = true;
    this.controls.rotateSpeed = 0.6;
    this.controls.enableDamping = false;
    this.controls.screenSpacePanning = true;
    this.controls.minZoom = 0.6;
    this.controls.zoomSpeed = 0.8;
    this.controls.mouseButtons = { LEFT: THREE.MOUSE.PAN, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.ROTATE };
    this.controls.touches = { ONE: THREE.TOUCH.PAN, TWO: THREE.TOUCH.DOLLY_PAN };
    this.controls.addEventListener('start', () => {
      this.handling = true;
      // The user's own turn takes over from a glide.
      this.turnGoal = null;
    });
    this.controls.addEventListener('end', () => {
      this.handling = false;
    });
    this.controls.addEventListener('change', () => {
      if (this.handling) {
        this.azimuth = this.controls.getAzimuthalAngle();
        this.updateWalls();
      }
      this.schedule(true);
    });

    this.scene.add(this.lights);
    this.scene.add(this.room);
    this.scene.add(this.lounge);
    this.scene.add(this.people);
    this.scene.add(this.visitorGroup, this.catGroup);
    this.scene.add(this.robots);
    this.buildLights();
    this.buildRoom();

    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.intersectionObserver = typeof IntersectionObserver === 'function'
      ? new IntersectionObserver(entries => {
        this.onScreen = entries.some(entry => entry.isIntersecting);
        this.schedule();
      })
      : null;
    this.intersectionObserver?.observe(container);
    document.addEventListener('visibilitychange', this.onVisibility);
    // A context the GPU took away (a driver reset) comes back blank: draw again, also when still.
    this.renderer.domElement.addEventListener('webglcontextrestored', () => this.schedule(true));
    const canvas = this.renderer.domElement;
    canvas.addEventListener('pointerdown', this.onPointerDown);
    canvas.addEventListener('pointermove', this.onPointerMove);
    canvas.addEventListener('pointerup', this.onPointerUp);
    canvas.addEventListener('pointercancel', this.onPointerCancel);
    canvas.addEventListener('pointerleave', this.onPointerLeave);
    canvas.addEventListener('wheel', this.onWheel, { passive: false });
    canvas.addEventListener('contextmenu', this.onContextMenu);
    this.resize();
  }

  /**
   * Seat these people, each at their own seat (`seat`, see {@link seatNumbers}); a list with the
   * same people on the same seats only changes states and names.
   */
  setPeople(people: readonly OfficePerson[], label: (person: OfficePerson) => PersonLabel): void {
    if (this.disposed) return;
    const sorted = [...people].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    const seats = seatNumbers(sorted);
    const order = sorted.map((person, i) => `${person.id}@${seats[i]}`);
    const same = order.length === this.order.length && order.every((key, i) => key === this.order[i]);
    if (!same) {
      this.order = order;
      this.seatEveryone(sorted, seats, label);
      for (const id of this.acts.keys()) if (!this.seated.has(id)) this.acts.delete(id);
      for (const id of this.players.keys()) if (!this.seated.has(id)) this.players.delete(id);
      this.seatPlayers();
    } else {
      for (const person of sorted) {
        const seat = this.seated.get(person.id);
        if (!seat) continue;
        this.applyPerson(seat, person, label(person));
      }
    }
    this.layPresents();
    this.followArranging();
    this.dirty = true;
    this.schedule();
  }

  /**
   * How far the office server's clock is ahead of this computer's, in milliseconds. Every figure
   * moves by the server's clock, so two computers whose own clocks differ still show the same walk.
   */
  setClock(offsetMs: number): void {
    this.clockOffset = Number.isFinite(offsetMs) ? offsetMs : 0;
  }

  /** Now on the office server's clock, in seconds. */
  private now(): number {
    return (Date.now() + this.clockOffset) / 1000;
  }

  setOptions(options: SceneOptions): void {
    if (this.disposed) return;
    const palette = options.night ? NIGHT : DAY;
    const stillChanged = options.still !== this.still;
    this.still = options.still;
    this.bubbles.setStill(options.still);
    // Drawn still, everyone sits.
    if (options.still) this.clearRoaming();
    const reworded = options.words !== this.words;
    this.words = options.words;
    if (reworded && palette === this.palette) this.buildRoom();
    if (palette !== this.palette) {
      this.palette = palette;
      // Every colour of the room changes, so build it again with the people in it.
      const kept = [...this.seated.keys()].flatMap(id => {
        const seat = this.seated.get(id);
        return seat ? [{ person: seat.person, name: seat.labelName.textContent ?? seat.person.name, title: seat.label.title }] : [];
      });
      const visiting = this.visitor?.info ?? null;
      this.clearRoom();
      this.buildLights();
      this.buildRoom();
      if (visiting) this.buildVisitor(visiting);
      this.order = [];
      const labels = new Map(kept.map(entry => [entry.person.id, { name: entry.name, title: entry.title }]));
      this.setPeople(kept.map(entry => entry.person), person => labels.get(person.id) ?? { name: person.name, title: '' });
      const placing = this.placing;
      if (placing) {
        this.buildGhost(placing);
        this.putPlacing(placing, placing.place);
      }
      this.drawThings();
    }
    if (stillChanged) this.dirty = true;
    this.schedule();
  }

  /** Put the camera back where it starts, turned as at first; while arranging, back in front of the desk. */
  resetView(): void {
    const walked = this.roaming.view;
    if (walked) {
      const me = this.me();
      if (me) walked.reset(me.follower.pose.heading);
      return;
    }
    if (this.placing) {
      this.turnTo(VIEW_AZIMUTH, VIEW_ELEVATION, !this.still);
      this.aimLounge(!this.still);
      return;
    }
    const arranging = this.arranging && this.seated.get(this.arranging.id);
    if (arranging) {
      this.turnTo(this.frontOf(arranging), ARRANGE_ELEVATION, !this.still);
      this.aimArranging(arranging, !this.still);
      return;
    }
    this.focusId = null;
    this.showRoom(VIEW_AZIMUTH);
  }

  /**
   * Turn the view a step around the room, or around the desk being arranged: -1 to the left, 1 to
   * the right (the room's near side moves that way).
   */
  turn(direction: -1 | 1): void {
    if (this.disposed) return;
    if (this.roaming.view) {
      this.roaming.view.turn(-direction * TURN_STEP);
      return;
    }
    const from = this.turnGoal ?? { azimuth: this.azimuth, elevation: this.elevation };
    const azimuth = from.azimuth - direction * TURN_STEP;
    const glide = !this.still;
    this.turnTo(azimuth, from.elevation, glide);
    const arranging = this.arranging && this.seated.get(this.arranging.id);
    if (this.placing) {
      this.aimLounge(glide);
    } else if (arranging) {
      this.aimArranging(arranging, glide);
    } else if (this.focusId === null) {
      // The whole room in view, framed again for where it is turned: a long room turned across fits.
      const room = this.roomFrame(azimuth, from.elevation);
      const zoom = Math.min(
        (this.camera.right - this.camera.left) / room.width,
        (this.camera.top - this.camera.bottom) / room.height,
      );
      this.focusGoal = { target: room.target, zoom: THREE.MathUtils.clamp(zoom, this.controls.minZoom, this.closest()) };
      if (!glide) this.stepFocus(1);
    }
  }

  /** Bring the camera close to one person's desk, or back to the whole room with null. */
  focus(id: string | null): void {
    if (this.disposed || id === this.focusId) return;
    if (id !== null) this.stopRoaming();
    this.focusId = id;
    // While a thing is placed the camera stays on the lounge; it comes back here when placing ends.
    if (this.placing) return;
    if (id === null) {
      if (this.arranging) this.resetView();
      else this.showRoom();
      return;
    }
    this.aimAt(id, !this.still);
  }

  /** The whole room in view again: from `azimuth`, or from the angle it is turned (or turning) to. */
  private showRoom(azimuth = this.turnGoal?.azimuth ?? this.azimuth): void {
    this.focusGoal = null;
    this.turnGoal = null;
    this.azimuth = azimuth;
    this.elevation = VIEW_ELEVATION;
    this.fitted = false;
    this.fit();
    this.controls.maxZoom = this.closest();
    this.updateWalls();
    this.schedule(true);
  }

  /**
   * Arrange one person's desk: the camera comes close so the desk top fills the view, its pan and zoom
   * are off so they never fight a drag (the wheel turns a thing instead), and the things on that desk
   * are moved through the returned handle. A new call ends the one before; null when that person is not
   * in the room.
   */
  arrange(id: string, listener: ArrangeListener): ArrangeHandle | null {
    this.stopArranging();
    this.stopPlacing();
    this.clearRoaming();
    const seat = this.seated.get(id);
    if (this.disposed || !seat) {
      listener.end?.();
      return null;
    }
    // The owner stays at the desk, as while it is the camera's focus.
    this.focusId = id;
    const arranger = new DeskArranger({
      element: this.renderer.domElement,
      camera: this.camera,
      frame: seat.group,
      desk: seat.desk,
      saved: seat.person.arrangement,
      listener,
      redraw: () => this.schedule(true),
    });
    const before = this.turnGoal?.azimuth ?? this.azimuth;
    this.arranging = { id, frame: seat.group, desk: seat.desk, arranger, listener, azimuth: before };
    // The desk alone, seen from the front: its owner's side, from above, wherever the seat faces.
    this.isolate(seat);
    this.controls.enabled = false;
    this.turnTo(this.frontOf(seat), ARRANGE_ELEVATION, !this.still);
    this.aimArranging(seat, !this.still);
    return arranger;
  }

  /** Ends arranging; what was moved and not kept goes back where the desk was built with it. */
  stopArranging(): void {
    const arranging = this.arranging;
    if (!arranging) return;
    this.arranging = null;
    arranging.arranger.dispose();
    this.isolate(null);
    this.controls.enabled = true;
    if (!this.disposed) this.turnTo(arranging.azimuth, VIEW_ELEVATION, !this.still);
    // The closer zoom stays allowed while the camera glides back (`stepFocus` lowers it as it goes),
    // so the controls do not snap it.
    if (!this.disposed && this.focusId) this.aimAt(this.focusId, !this.still);
    else this.controls.maxZoom = this.closest();
  }

  /** Carries on with the desk arranged when someone came or left or the room was drawn again. */
  private followArranging(): void {
    const arranging = this.arranging;
    if (!arranging) return;
    const seat = this.seated.get(arranging.id);
    if (!seat) {
      this.stopArranging();
      arranging.listener.end?.();
      return;
    }
    // Seats and figures drawn again (the room laid out anew, a new look) are drawn visible.
    this.isolate(seat);
    if (seat.desk !== arranging.desk || seat.group !== arranging.frame) {
      arranging.arranger.attach(seat.group, seat.desk);
      arranging.frame = seat.group;
      arranging.desk = seat.desk;
      // A new layout of the room put the camera back on a whole seat, in front of it.
      this.turnTo(this.frontOf(seat), ARRANGE_ELEVATION, false);
      this.aimArranging(seat, false);
    }
  }

  /**
   * Brings the desk top of a seat, and what stands on it, to fill {@link ARRANGE_FILL} of the view as
   * the camera will look at it once a turn under way ends.
   */
  private aimArranging(seat: Seated, glide: boolean): void {
    const angles = this.turnGoal ?? { azimuth: this.azimuth, elevation: this.elevation };
    const { right, up } = viewBasis(this.viewDir(angles.azimuth, angles.elevation));
    const middle = seat.group.localToWorld(new THREE.Vector3(0, DESK_HEIGHT + ARRANGE_HEIGHT / 2, 0));
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const corner = new THREE.Vector3();
    for (const x of [-SEAT_WIDTH / 2, SEAT_WIDTH / 2]) {
      for (const y of [DESK_HEIGHT, DESK_HEIGHT + ARRANGE_HEIGHT]) {
        for (const z of [-SIDE_DEPTH / 2, SIDE_DEPTH / 2]) {
          seat.group.localToWorld(corner.set(x, y, z)).sub(middle);
          minX = Math.min(minX, corner.dot(right));
          maxX = Math.max(maxX, corner.dot(right));
          minY = Math.min(minY, corner.dot(up));
          maxY = Math.max(maxY, corner.dot(up));
        }
      }
    }
    const share = Math.min(
      (this.camera.right - this.camera.left) / Math.max(0.01, maxX - minX),
      (this.camera.top - this.camera.bottom) / Math.max(0.01, maxY - minY),
    );
    const zoom = Math.max(this.deskZoom(), share * ARRANGE_FILL);
    const raise = ((this.camera.top - this.camera.bottom) / zoom) * ARRANGE_RAISE;
    const target = middle
      .addScaledVector(right, (minX + maxX) / 2)
      .addScaledVector(up, (minY + maxY) / 2 - raise);
    this.controls.maxZoom = Math.max(this.closest(), zoom);
    this.focusGoal = { target, zoom };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  private aimAt(id: string, glide: boolean): void {
    const seat = this.seated.get(id);
    if (!seat) return;
    const target = new THREE.Vector3(0, DESK_HEIGHT, 0.1);
    seat.group.localToWorld(target);
    this.focusGoal = { target, zoom: this.deskZoom() };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  /** Moves the camera `share` of the way to the focus goal. */
  private stepFocus(share: number): void {
    const goal = this.focusGoal;
    if (!goal) return;
    this.controls.target.lerp(goal.target, share);
    this.camera.zoom += (goal.zoom - this.camera.zoom) * share;
    if (share >= 1 || (this.controls.target.distanceTo(goal.target) < 0.005 && Math.abs(goal.zoom - this.camera.zoom) < 0.005)) {
      this.controls.target.copy(goal.target);
      this.camera.zoom = goal.zoom;
      this.focusGoal = null;
    }
    this.placeCamera();
    // Back from arranging, the zoom the user may reach comes down with the camera.
    if (!this.arranging) this.controls.maxZoom = Math.max(this.closest(), Math.min(this.controls.maxZoom, this.camera.zoom));
  }

  /** Turn the view to these angles: at once, or gliding over the next frames. */
  private turnTo(azimuth: number, elevation: number, glide: boolean): void {
    this.turnGoal = { azimuth, elevation };
    if (!glide) this.stepTurn(1);
    this.schedule(true);
  }

  /** Moves the view's angles `share` of the way to the turn goal. */
  private stepTurn(share: number): void {
    const goal = this.turnGoal;
    if (!goal) return;
    this.azimuth += (goal.azimuth - this.azimuth) * share;
    this.elevation += (goal.elevation - this.elevation) * share;
    if (share >= 1 || (Math.abs(goal.azimuth - this.azimuth) < 0.002 && Math.abs(goal.elevation - this.elevation) < 0.002)) {
      this.azimuth = goal.azimuth;
      this.elevation = goal.elevation;
      this.turnGoal = null;
    }
    this.placeCamera();
    this.updateWalls();
  }

  /** Puts the camera on the view's line through what it looks at, the height of the view held. */
  private placeCamera(): void {
    const polar = Math.PI / 2 - this.elevation;
    this.controls.minPolarAngle = polar;
    this.controls.maxPolarAngle = polar;
    this.camera.position.copy(this.controls.target).addScaledVector(this.viewDir(), CAMERA_DISTANCE);
    this.camera.up.set(0, 1, 0);
    this.camera.lookAt(this.controls.target);
    this.camera.updateProjectionMatrix();
    this.controls.update();
  }

  /** The way from what the camera looks at to the camera, for these angles. */
  private viewDir(azimuth = this.azimuth, elevation = this.elevation): THREE.Vector3 {
    return viewDirection(azimuth, elevation);
  }

  /** The angle about the vertical that looks at a seat's desk from its owner's side, the nearest to now. */
  private frontOf(seat: Seated): number {
    return nearestAngle(this.turnGoal?.azimuth ?? this.azimuth, seat.group.rotation.y);
  }

  /** Leaves out every wall that stands between the camera and the room. */
  private updateWalls(): void {
    const near = this.roaming.camera;
    if (near) {
      // Seen from in the room, a wall is left out while the camera is on its far side.
      for (const wall of this.walls) wall.group.visible = wall.out.dot(near.position) - wall.out.dot(wall.at) < -0.05;
      return;
    }
    const view = this.viewDir();
    for (const wall of this.walls) wall.group.visible = !wallFacesViewer(wall.out, view);
  }

  /**
   * While a desk is arranged only it is drawn: no room, no other seat, no chair or figure, and a soft
   * shadow under it. Null draws everything again.
   */
  private isolate(seat: Seated | null): void {
    this.room.visible = !seat;
    this.lounge.visible = !seat;
    this.visitorGroup.visible = !seat;
    this.catGroup.visible = !seat;
    this.robots.visible = !seat;
    if (this.snowField) this.snowField.group.visible = !seat;
    for (const child of this.people.children) child.visible = !seat || child === seat.group;
    for (const other of this.seated.values()) {
      const sitter = other.character.root.parent;
      if (sitter) sitter.visible = other !== seat;
    }
    this.stage?.group.removeFromParent();
    if (seat) {
      if (!this.stage) {
        const group = buildSeatStand(this.palette, this.materials, this.geometries);
        const shadow = buildBlob(this.blob, 1, 0.32, this.materials);
        shadow.scale.set(SEAT_WIDTH + 0.7, SIDE_DEPTH + 0.8, 1);
        group.add(shadow);
        // The room's lamps are left out with it; in the evening the desk keeps its own.
        if (this.palette.night) {
          const glow = new THREE.PointLight('#ffc98a', 9, 7, 1.6);
          glow.position.set(0, 2.3, 0.2);
          group.add(glow);
        }
        this.stage = { group, shadow };
      }
      seat.group.add(this.stage.group);
    }
    this.schedule(true);
  }

  /** Show what `personId` said as a bubble over their figure; false when they are not in the room. */
  say(personId: string, text: string): boolean {
    if (this.disposed) return false;
    return this.bubbles.say(personId, text);
  }

  /**
   * The things bought for the office, as the server sent them: those with a place stand in the lounge,
   * which is drawn while any does.
   */
  setRoomThings(things: readonly RoomThing[]): void {
    if (this.disposed) return;
    // Someone who puts a thing down keeps it where it was until its new place is here.
    const before = new Map(this.things.map(thing => [thing.id, thing]));
    this.things = [...things];
    for (const thing of things) {
      const was = before.get(thing.id);
      if (was && JSON.stringify(was.place) !== JSON.stringify(thing.place)) this.roaming.thingPlaced(thing.id);
    }
    this.drawThings();
  }

  /** A thing as the room shows it: what the user just did with it, or the server's word. */
  private thingNow(thing: RoomThing): RoomThing {
    const left = this.left.get(thing.id);
    return left ? { ...thing, ...left } : thing;
  }

  /**
   * The season the office server dresses the room for, null for none. At New Year a snowy garden lies
   * round the building and it snows there, a tree with presents stands in the front corner on the right,
   * garlands and wreaths hang on the walls beside a sign that counts the days, everyone wears a Santa hat
   * (a crown stays a crown) and the visitor comes as Santa Claus.
   */
  setSeason(season: Season | null): void {
    if (this.disposed || season === this.season) return;
    this.season = season;
    this.buildRoom();
    this.refreshSnow();
    // The garden is seen with the room.
    this.reframe();
    for (const seat of this.seated.values()) this.redress(seat, seat.person);
    if (this.visitor) this.buildVisitor(this.visitor.info);
    this.dirty = true;
    this.schedule(true);
  }

  /**
   * The snowmen the office server keeps while the room is dressed for New Year, null from a server
   * that keeps none.
   */
  setSnowmen(snowmen: readonly Snowman[] | null): void {
    if (this.disposed) return;
    this.snowmen = snowmen ? [...snowmen] : null;
    if (!snowmen) this.endSnowPress();
    this.snowField?.setSnowmen(this.snowmen ?? []);
    this.dirty = true;
    this.schedule(true);
  }

  /** What is written on the whiteboards; null while nobody can write on them. */
  setBoard(board: Board | null): void {
    if (this.disposed) return;
    this.board = board;
    this.roamRoom = null;
    this.writeBoards();
    this.dirty = true;
    this.schedule(true);
  }

  private writeBoards(): void {
    for (const [id, drawn] of this.drawnThings) {
      if (drawn.item !== WHITEBOARD) continue;
      drawn.part.write?.('front', this.board && notesOn(this.board, id, 'front'));
      drawn.part.write?.('back', this.board?.sides ? notesOn(this.board, id, 'back') : null);
    }
  }

  /** What the user did with the snow and the server refused goes back as the server keeps it. */
  forgetSnow(): void {
    if (this.disposed || !this.snowField) return;
    this.snowField.forget();
    this.dirty = true;
    this.schedule(true);
  }

  /** At New Year the snowmen in the garden round the room as it is now; none in any other season. */
  private refreshSnow(): void {
    if (this.disposed) return;
    this.roamRoom = null;
    if (!this.garden) {
      this.endSnowPress();
      this.snowField?.group.removeFromParent();
      this.snowField?.dispose();
      this.snowField = null;
      return;
    }
    if (!this.snowField) {
      this.snowField = new SnowField(this.materials, this.geometries);
      this.snowField.group.visible = !this.arranging;
      this.scene.add(this.snowField.group);
      this.snowField.setSnowmen(this.snowmen ?? []);
    }
    this.snowField.lay(this.garden);
    this.dirty = true;
  }

  // --- the cats --------------------------------------------------------------------------------------

  /** The cats' bowls as the office server keeps them; null while it keeps none. */
  setBowls(bowls: Bowls | null): void {
    if (this.disposed) return;
    const came = (bowls === null) !== (this.bowls === null);
    this.bowls = bowls;
    for (const id of BOWLS) {
      const at = bowls?.[id].at ?? null;
      if (at === this.filled[id].at) continue;
      this.filled[id].at = at;
      this.filled[id].heard = this.now();
    }
    if (came) {
      this.targets = null;
      this.roamRoom = null;
      this.standBowls();
    }
    this.dirty = true;
    this.schedule(true);
  }

  /** Where the bowls stand and the cats settle in the room as it is, clear of the things among the desks. */
  private ground(): { plan: FloorPlan; mat: Point; spots: CatSpot[] } {
    if (this.catGround?.plan === this.plan) return this.catGround;
    const { floor } = this.plan;
    const covers = this.officeCovers().map(cover => ({
      minX: cover.minX + floor.minX, maxX: cover.maxX + floor.minX, minZ: cover.minZ + floor.minZ, maxZ: cover.maxZ + floor.minZ,
    }));
    const chairs = [...this.seated.values()].map(seat => ({ ...seat.home.chair, rung: seat.home.rung }));
    const windows = windowsOf(floor, false).map(pane => pane.x);
    this.catGround = { plan: this.plan, mat: matSpot(this.plan, covers), spots: catSpots(this.plan, chairs, windows, covers) };
    for (const cat of this.cats.values()) cat.stops.clear();
    return this.catGround;
  }

  private standBowls(): void {
    if (!this.bowlSet) return;
    this.bowlSet.object.visible = this.bowls !== null;
    const { mat } = this.ground();
    this.bowlSet.object.position.set(mat.x, 0, mat.z);
  }

  /**
   * Shows how full the bowls are. The server says a bowl is full from the moment someone asked to fill
   * it; here it fills once their figure stands there and pours, or at once when no figure is on its way.
   */
  private showBowls(now: number): void {
    const { bowls, bowlSet } = this;
    if (!bowls || !bowlSet) return;
    for (const id of BOWLS) {
      const state = this.filled[id];
      const at = state.at === null ? null : state.at / 1000;
      if (at === null) state.full = null;
      else if (state.full === null || state.full < at) {
        const pours = this.still ? at : this.poursAt(id, bowls[id].by, at, now, state.heard);
        if (pours !== null && now >= pours) state.full = Math.max(at, pours);
      }
      bowlSet.fill(id, bowlLevelAt(state.full === null ? null : state.full * 1000, bowls[id].lasts, now));
    }
  }

  /** When the food or water of a filling asked for at `at` falls into the bowl, or null while that is not known yet. */
  private poursAt(id: BowlId, by: string | null, at: number, now: number, heard: number): number | null {
    if (by !== null) {
      const act = this.acts.get(by)?.find(one => one.kind === 'fill' && one.interaction.target === bowlTarget(id) && !one.skipped && one.start >= at);
      const stay = act && this.actWalkFor(this.seated.get(by), act)?.segments.find(segment => segment.kind === 'stay');
      if (stay) return (stay.t0 + stay.t1) / 2;
    }
    // The walk may be heard of a moment after the bowl; without one, someone who walks about poured it.
    return now - heard > 2 || now - at > 60 ? at + 2 : null;
  }

  /** Whether a bowl had nothing in it at `t`, as far as is known here. */
  private bowlEmptyAt(id: BowlId, t: number): boolean {
    const { bowls } = this;
    if (!bowls) return false;
    const { full } = this.filled[id];
    return full === null || full > t || bowlLevelAt(full * 1000, bowls[id].lasts, t) <= 0;
  }

  /** Where a cat goes in a slot, worked out once the slot began, so filling a bowl never moves a cat under way. */
  private catStopFor(id: CatId, stops: Map<number, CatStop | null>, slot: number, now: number): CatStop | null {
    const kept = stops.get(slot);
    if (kept !== undefined) return kept;
    const { mat, spots } = this.ground();
    const start = slot * NATURES[id].slot;
    const stop = catStop(id, this.plan, spots, this.bowls ? mat : null, bowl => this.bowlEmptyAt(bowl, start), slot);
    if (start > now) return stop;
    stops.set(slot, stop);
    for (const old of stops.keys()) if (old < catSlot(id, now) - 8) stops.delete(old);
    return stop;
  }

  /** Both cats where they are at `now`. */
  private moveCats(now: number, animate: boolean, delta: number): void {
    if (this.seated.size === 0) return;
    const { mat } = this.ground();
    const fillings = this.bowls ? BOWLS.flatMap(bowl => {
      const { full } = this.filled[bowl];
      return full === null ? [] : [{ bowl, at: full }];
    }) : [];
    for (const id of CATS) {
      let cat = this.cats.get(id);
      if (!cat) {
        cat = { figure: buildCat(id, this.materials, this.geometries), stops: new Map(), meowed: 0 };
        this.cats.set(id, cat);
        this.catGroup.add(cat.figure.root);
        this.bubbles.anchor(id, cat.figure.labelAnchor);
      }
      const { figure, stops } = cat;
      const pose = catPose(id, this.plan, this.bowls ? mat : null, slot => this.catStopFor(id, stops, slot, now), fillings, now);
      figure.root.visible = pose !== null;
      if (!pose) continue;
      figure.update(pose, now, delta, !animate);
      // By an empty bowl it says so, once each time it comes.
      if (animate && pose.doing === 'beg' && cat.meowed !== pose.since && now - pose.since > 1.5 && now - pose.since < 6) {
        cat.meowed = pose.since;
        this.bubbles.say(id, this.words.meow);
      }
    }
  }

  /** A click on a cat strokes it: it purrs, on this computer alone. False for anything else. */
  private strokeCat(target: string): boolean {
    const id = CATS.find(cat => target === `cat.${cat}`);
    return id !== undefined && this.bubbles.say(id, this.words.purr);
  }

  /** The office's visitor while the server says one visits, walking the aisles; null for none. */
  setVisitor(visitor: OfficeVisitor | null): void {
    if (this.disposed) return;
    const current = this.visitor;
    if (current && visitor && current.info.name === visitor.name && current.info.since === visitor.since) {
      current.info = visitor;
      return;
    }
    if (!current && !visitor) return;
    if (visitor) this.buildVisitor(visitor);
    else this.removeVisitor();
    this.dirty = true;
    this.schedule(true);
  }

  /** The visitor's figure and name tag, built for the season. */
  private buildVisitor(info: OfficeVisitor): void {
    this.removeVisitor();
    const character = buildCharacter(visitorLook(this.season === 'newyear'), this.materials, this.geometries, hashId(`visitor:${info.name}`));
    // Standing all the while, a mug in hand.
    character.setState('idle');
    character.motion.stand = 1;
    character.update(0, 10);
    const element = document.createElement('div');
    element.className = 'office-name office-name-visitor';
    const name = document.createElement('span');
    name.className = 'office-name-text';
    name.textContent = info.name;
    element.append(name);
    element.title = info.name;
    const labelObject = new CSS2DObject(element);
    labelObject.center.set(0.5, 1);
    character.labelAnchor.add(labelObject);
    character.root.visible = false;
    this.visitorGroup.add(character.root);
    this.bubbles.anchor(VISITOR_ID, character.labelAnchor);
    if (this.visitorSaid?.since !== info.since) this.visitorSaid = { since: info.since, slots: new Set() };
    // A timer rather than the frames: a still room draws none while nothing changes.
    const timer = setInterval(() => this.visitorTalks(), 1000);
    this.visitor = { info, character, labelObject, spots: [], plan: null, stops: new Map(), timer };
  }

  private removeVisitor(): void {
    const visitor = this.visitor;
    if (!visitor) return;
    this.visitor = null;
    clearInterval(visitor.timer);
    this.bubbles.retain([...this.seated.keys(), ...this.cats.keys()]);
    visitor.labelObject.removeFromParent();
    visitor.character.root.removeFromParent();
    visitor.character.dispose();
  }

  /** The spots worth a stop in the room as it is, made again when the room changed. */
  private visitorSpots(visitor: VisitorFigure): void {
    if (visitor.plan === this.plan) return;
    const seats = [...this.seated.values()];
    visitor.spots = visitSpots(this.plan, seats.map(seat => seat.home), windowsOf(this.plan.floor, false).map(pane => pane.x), seats.map(seat => seat.person.id));
    visitor.plan = this.plan;
    visitor.stops.clear();
  }

  /** The spot of stop `slot`, worked out once by who is at their desk now. */
  private visitorStop(visitor: VisitorFigure, slot: number): VisitSpot | null {
    const kept = visitor.stops.get(slot);
    if (kept !== undefined) return kept;
    const present = new Set([...this.seated.values()].filter(seat => listensToVisitor(seat.person)).map(seat => seat.person.id));
    const stop = visitStop(visitor.spots, present, visitor.info.since / 1000, slot);
    visitor.stops.set(slot, stop);
    for (const old of visitor.stops.keys()) if (old < slot - 3) visitor.stops.delete(old);
    return stop;
  }

  /**
   * Once the visitor has reached the chair of someone at their desk, tells the page, once a stop and as
   * often as the office's admin set ({@link visitTalks}), so it shows their word over the visitor and in
   * the chat. Nothing while the page is hidden: a stop reached
   * meanwhile is told when the page shows again before the stop is over.
   */
  private visitorTalks(): void {
    const visitor = this.visitor;
    const said = this.visitorSaid;
    if (!visitor || !said || this.disposed || !this.visible) return;
    const now = this.now();
    if (now * 1000 < visitor.info.since || now * 1000 >= visitor.info.until) return;
    this.visitorSpots(visitor);
    const since = visitor.info.since / 1000;
    const slot = visitSlot(since, now);
    if (said.slots.has(slot)) return;
    const stop = this.visitorStop(visitor, slot);
    if (!stop?.person) return;
    const present = [...this.seated.values()].filter(seat => listensToVisitor(seat.person)).length;
    if (!visitTalks(slot, visitor.info.talkMinutes, present)) return;
    const arrival = visitArrival(this.plan, at => this.visitorStop(visitor, at), since, slot);
    if (arrival === null || now < arrival) return;
    said.slots.add(slot);
    for (const old of said.slots) if (old < slot - 3) said.slots.delete(old);
    const seat = this.seated.get(stop.person);
    if (!seat || !listensToVisitor(seat.person)) return;
    this.onVisitorTalk?.({ person: seat.person, slot, at: Math.round(arrival * 1000) });
  }

  /** The visitor where they are at `now`, hidden outside the visit. */
  private moveVisitor(now: number, animate: boolean, elapsed: number, delta: number): void {
    const visitor = this.visitor;
    if (!visitor) return;
    this.visitorSpots(visitor);
    const ms = now * 1000;
    const pose = ms >= visitor.info.since && ms < visitor.info.until
      ? visitorPose(this.plan, slot => this.visitorStop(visitor, slot), visitor.info.since / 1000, now)
      : null;
    const root = visitor.character.root;
    root.visible = pose !== null;
    if (!pose) return;
    root.position.set(pose.x, 0, pose.z);
    root.rotation.y = pose.heading;
    visitor.character.motion.walk = animate ? pose.walk : 0;
    visitor.character.motion.step = pose.step;
    visitor.character.update(elapsed, delta);
  }

  /**
   * The gifts under way, as the office server sent them; null from a server without gifts. The office's
   * robot brings each from its dock to the desk it is for, the person drinks or eats it a little at a time,
   * and the same robot takes the empties back: all from when the server says it starts, so every computer
   * shows the same moment.
   */
  setGifts(gifts: readonly OfficeGift[] | null): void {
    if (this.disposed) return;
    const had = this.gifts !== null;
    this.gifts = gifts ? [...gifts] : null;
    if (had !== (gifts !== null)) this.roamRoom = null;
    if (had !== (gifts !== null)) this.refreshSnow();
    const keep = new Map((this.gifts ?? []).map(gift => [gift.id, giftsKey([gift])]));
    for (const [id, drawn] of this.drawnGifts) {
      if (keep.get(id) === drawn.key) continue;
      this.removeGift(drawn);
      this.drawnGifts.delete(id);
    }
    this.dirty = true;
    this.schedule(true);
  }

  /**
   * The songs on the office's music box, as the office server sent them; null from a server without one,
   * or with it turned off: then no box stands in the room. Its lights go by the server's clock.
   */
  setMusic(plays: readonly Play[] | null): void {
    if (this.disposed) return;
    const had = this.music !== null;
    this.music = plays;
    if (had !== (plays !== null)) {
      this.plan = floorPlan(this.layout, this.floorBounds(this.layout), plays !== null);
      this.buildRoom();
      this.refreshSnow();
    }
    this.dirty = true;
    this.schedule(true);
  }

  /**
   * The matches under way on the office's foosball tables: whoever plays one stands at it until it is
   * over, then goes back to their chair. A table nobody plays on any more is put back at rest.
   */
  setFoosball(matches: readonly FoosballMatch[]): void {
    if (this.disposed) return;
    this.foosball = matches.filter(match => match.stage === 'playing');
    const tables = new Set(this.foosball.map(match => match.table));
    for (const [id, drawn] of this.drawnThings) if (!tables.has(id)) drawn.part.show?.(null);
    this.seatPlayers();
    this.schedule(true);
  }

  /** What is played on the table `id` now, as the players' frame says. */
  showFoosball(id: number, frame: readonly number[]): void {
    if (this.disposed || !this.foosball.some(match => match.table === id)) return;
    const game = readFrame(frame);
    if (game) this.drawnThings.get(id)?.part.show?.(game);
  }

  private seatPlayers(): void {
    for (const match of this.foosball) {
      for (const id of [match.by, match.to]) {
        if (id === null || !this.seated.has(id)) continue;
        const player = this.players.get(id);
        if (player?.match.id === match.id) player.match = match;
        else this.players.set(id, { match, walk: null, plan: null, home: null, targets: null, start: null, over: false });
      }
    }
    for (const player of this.players.values()) player.over ||= !this.foosball.some(match => match.id === player.match.id);
  }

  /** The walk of someone at the foosball table at `now`; null for everyone else, and once they sit again. */
  private playNow(seat: Seated, now: number): Walk | null {
    const id = seat.person.id;
    const player = this.players.get(id);
    if (!player) return null;
    // Out walking about, they come back to their chair first.
    if (this.roaming.holds(id)) {
      if (player.over) this.players.delete(id);
      return null;
    }
    if (player.over) {
      if (player.walk && !player.walk.recalled) player.walk = recallWalk(player.walk, seat.home, now);
      if (player.walk && now < player.walk.end && id !== this.focusId) return player.walk;
      this.players.delete(id);
      return null;
    }
    // Their desk looked at up close, the figure sits; it is at the table again once that is over.
    if (id === this.focusId) return null;
    const { table } = player.match;
    const drawn = this.drawnThings.get(table);
    const side = sideOf(player.match, id);
    if (!drawn || side === null) return null;
    const targets = this.actTargets();
    if (player.plan !== this.plan || player.home !== seat.home || player.targets !== targets) {
      const { x, z } = drawn.object.position;
      const corner = this.lounge.position;
      const spot = playSpot(this.plan, seat.home, side, table, { x: x + corner.x, z: z + corner.z, turn: drawn.place.turn }, targets);
      // Seen from the start, everyone walks there at the same moment; heard of late, the figure sets out now.
      const since = player.match.since / 1000 + PLAY_DELAY;
      player.start ??= seat.follower.joined && now > since + JOIN_GRACE ? now : since;
      player.walk = buildWalk(seat.home, spot.path, spot.face, player.start, PLAY_MOST, `play:${player.match.id}`);
      player.plan = this.plan;
      player.home = seat.home;
      player.targets = targets;
    }
    return player.walk && now >= player.walk.start && now < player.walk.end ? player.walk : null;
  }

  private buildGift(gift: OfficeGift, item: GiftItem): DrawnGift {
    const robot = buildRobot(this.materials, this.geometries);
    robot.root.visible = false;
    this.robots.add(robot.root);
    const drawn: DrawnGift = {
      gift, key: giftsKey([gift]), item, robot,
      model: buildGiftModel(item, this.materials, this.geometries),
      held: buildHeldModel(item, this.materials, this.geometries),
      heldIn: null, plan: null, home: null, way: [], times: null, sips: [], face: 0, distance: 0,
    };
    this.drawnGifts.set(gift.id, drawn);
    return drawn;
  }

  private removeGift(drawn: DrawnGift): void {
    drawn.robot.root.removeFromParent();
    drawn.model.group.removeFromParent();
    drawn.held.group.removeFromParent();
  }

  /** Every robot, gift and the dock gone: the room is built again, and they with it at the next frame. */
  private clearGifts(): void {
    for (const drawn of this.drawnGifts.values()) this.removeGift(drawn);
    this.drawnGifts.clear();
    this.robots.clear();
    this.dock = null;
    this.treats.clear();
  }

  /** The robot's way to a chair and the gift's moments, made again when the room or the chair changed. */
  private layGift(drawn: DrawnGift, seat: Seated): void {
    if (drawn.plan === this.plan && drawn.home === seat.home && drawn.times) return;
    seat.group.updateWorldMatrix(true, false);
    const spot = seat.group.localToWorld(new THREE.Vector3(GIFT_SPOT.x, 0, GIFT_SPOT.z));
    const way = robotWay(this.plan, seat.home);
    const stand = way[way.length - 1] ?? spot;
    drawn.way = way;
    drawn.face = Math.atan2(spot.x - stand.x, spot.z - stand.z);
    drawn.distance = Math.hypot(spot.x - stand.x, spot.z - stand.z);
    drawn.times = giftTimes(drawn.gift, wayLength(way));
    drawn.sips = sipsOf(drawn.gift, drawn.times);
    drawn.plan = this.plan;
    drawn.home = seat.home;
  }

  /** Whether a seated person's figure is there to drink or eat: at the desk, in the chair and awake. */
  private canTreat(seat: Seated): boolean {
    const person = seat.person;
    return !awayFromDesk(person) && poseOf(person) !== 'offline' && seat.character.motion.stand < 0.5 && !seat.character.motion.act
      && !this.roaming.holds(person.id);
  }

  /**
   * Every gift where it is at `now`: its robot in the kitchen, on the way or at the desk, the gift on the
   * counter, the tray or the desk (in the hand while a sip has it), how much is left; and per person the gift their figure
   * drinks or eats, for the figures to be moved after.
   */
  private moveGifts(now: number, elapsed: number): void {
    this.treats.clear();
    this.giftSeats.clear();
    const gifts = this.gifts;
    if (!gifts) {
      if (this.dock) this.clearGifts();
      return;
    }
    if (!this.dock) {
      const pad = buildDock(this.materials, this.geometries);
      const robot = buildRobot(this.materials, this.geometries);
      this.robots.add(pad, robot.root);
      this.dock = { pad, robot };
    }
    const dock = robotDock(this.plan);
    this.dock.pad.position.set(dock.x, 0, dock.z);
    const order = { x: this.plan.kitchen.minX + ORDER_SPOT.x, z: this.plan.kitchen.minZ + ORDER_SPOT.z };
    let out = false;
    for (const gift of gifts) {
      const item = gift.item as GiftItem;
      const seat = this.seated.get(gift.to);
      const drawn = this.drawnGifts.get(gift.id) ?? (seat ? this.buildGift(gift, item) : null);
      if (!drawn) continue;
      if (!seat) {
        drawn.robot.root.visible = false;
        drawn.model.group.removeFromParent();
        continue;
      }
      this.layGift(drawn, seat);
      const times = drawn.times;
      if (!times) continue;
      const robot = drawn.robot;
      const pose = robotAt(drawn.way, drawn.face, times, now);
      robot.root.visible = pose !== null;
      if (pose) {
        out = true;
        // Up on its pad while it is at the counter.
        const onPad = Math.max(0, 1 - Math.hypot(pose.x - dock.x, pose.z - dock.z) / 0.35);
        robot.root.position.set(pose.x, 0.03 * onPad, pose.z);
        robot.root.rotation.y = pose.heading;
        robot.update(elapsed, pose.moving, pose.reach, pose.kitchen ? dock.x - order.x : drawn.distance);
      }
      const where = giftWhere(times, now);
      const level = levelAt(drawn.sips, times, now);
      const model = drawn.model;
      if (model.setLeft) model.setLeft(drawn.sips.length - takenAt(drawn.sips, times, now), drawn.sips.length);
      else model.setLevel(level);
      if (where === 'tray' && pose) {
        if (model.group.parent !== robot.tray) robot.tray.add(model.group);
        model.group.position.set(0, 0, 0);
        // Turned as it will stand on the desk, so it does not turn as it is set down.
        model.group.rotation.set(0, seat.group.rotation.y + GIFT_TURN - robot.root.rotation.y, 0);
      } else if (where === 'counter') {
        if (model.group.parent !== this.robots) this.robots.add(model.group);
        model.group.position.set(order.x, KITCHEN.top + 0.006, order.z);
        model.group.rotation.set(0, seat.group.rotation.y + GIFT_TURN, 0);
      } else if (where === 'desk') {
        if (model.group.parent !== seat.group) seat.group.add(model.group);
        model.group.position.set(GIFT_SPOT.x, DESK_HEIGHT, GIFT_SPOT.z);
        model.group.rotation.set(0, GIFT_TURN, 0);
      } else {
        model.group.removeFromParent();
      }
      // A sip only while it is on the desk and the person sits at it.
      if (where === 'desk') this.giftSeats.add(gift.to);
      const eating = where === 'desk' && this.canTreat(seat);
      const sip = eating && now >= times.served && now < times.finished ? sipAt(drawn.sips, now) : null;
      const holding = sip !== null && sip.phase >= HELD_FROM && sip.phase < HELD_UNTIL;
      if (model.lifted) model.lifted.visible = !holding;
      if (drawn.heldIn !== seat.character) {
        seat.character.held.add(drawn.held.group);
        drawn.heldIn = seat.character;
      }
      drawn.held.group.visible = holding;
      drawn.held.setLevel(level);
      drawn.held.setBitten?.(holding && sip.phase >= MOUTH_UNTIL);
      if (eating) {
        const held = HELD[drawn.item];
        this.treats.set(gift.to, {
          phase: sip ? sip.phase : -1,
          at: { x: -GIFT_SPOT.x, y: DESK_HEIGHT, z: SITTER_Z - GIFT_SPOT.z },
          height: held.height * HELD_SCALE,
          kind: treatOf(drawn.item),
          tilt: held.tilt,
        });
      }
    }
    // The robot waits at the counter's end while none is out.
    const waiting = this.dock.robot;
    waiting.root.visible = !out;
    waiting.root.position.set(dock.x, 0.03, dock.z);
    waiting.root.rotation.y = 0;
    waiting.update(elapsed, 0, 0, 0);
  }

  /**
   * Someone asked to do something in the room (`interaction`, as the office server keeps it): their
   * figure walks there a little after the server took it, does it and walks back, on every computer at
   * the same moment. The same interaction told twice is shown once. False when it is nothing a figure
   * does.
   */
  interact(personId: string, interaction: Interaction): boolean {
    if (this.disposed || !isActKind(interaction.kind) || actOf(interaction.target) !== interaction.kind) return false;
    const before = this.acts.get(personId) ?? [];
    if (before.some(act => act.interaction.id === interaction.id)) return true;
    const now = this.now();
    const seat = this.seated.get(personId);
    const list = before.filter(act => !this.actOver(seat, act, now));
    const last = list[list.length - 1];
    const busyUntil = last ? this.actWalkFor(seat, last)?.end ?? last.start : null;
    const idle = seat && !staysSeated(seat.person) ? this.idleSinceOf(seat) : null;
    const start = actStart(interaction.at, busyUntil, t => (seat && idle !== null ? walkAt(this.plan, seat.home, seat.seed, idle, t) : null));
    list.push({
      interaction, kind: interaction.kind, start, heard: now,
      walk: null, plan: null, home: null, targets: null, shown: false, skipped: false,
    });
    list.sort((a, b) => a.start - b.start);
    this.acts.set(personId, list);
    this.schedule();
    return true;
  }

  /**
   * Place a thing for the office: it stands where it was, or at a free spot among the desks (in the
   * lounge when they have none), follows a drag, turns with the wheel, and is moved and turned through
   * the returned handle. The room grows (the lounge, or the floor in front of the last row) only while
   * the thing is put there. Nothing is sent from here; the page reads the place. A new call ends the
   * one before.
   */
  placeThing(request: PlaceRequest, listener: PlaceListener): PlaceHandle | null {
    this.stopPlacing();
    this.stopArranging();
    this.clearRoaming();
    if (this.disposed || !roomItemSlot(request.item)) {
      listener.end?.();
      return null;
    }
    const placing: Placing = {
      request,
      listener,
      object: new THREE.Group(),
      part: { object: new THREE.Group() },
      materials: [],
      footprint: { minX: 0, maxX: 0, minZ: 0, maxZ: 0 },
      place: { x: LOUNGE_WIDTH / 2, z: LOUNGE_DEPTH / 2, turn: 0 },
      wanted: null,
      drag: null,
      reframe: false,
      wheel: 0,
      azimuth: this.turnGoal?.azimuth ?? this.azimuth,
    };
    this.buildGhost(placing);
    this.placing = placing;
    this.press = null;
    // The thing moved leaves its spot first, so it may stand there again.
    this.drawThings();
    this.putPlacing(placing, request.place ?? this.freeOfficePlace(placing.footprint, 0) ?? this.freePlace(placing.footprint));
    this.controls.enabled = false;
    this.setCursor('move');
    this.aimLounge(!this.still);
    const current = () => (this.placing === placing ? placing : null);
    return {
      place: () => ({ ...placing.place }),
      turn: by => {
        const live = current();
        if (live) this.putPlacing(live, { ...live.place, turn: live.place.turn + by });
      },
      move: (right, up) => {
        const live = current();
        if (!live) return;
        const view = this.viewDir();
        const across = new THREE.Vector2(viewBasis(view).right.x, viewBasis(view).right.z).normalize();
        const away = new THREE.Vector2(-view.x, -view.z).normalize();
        const office = this.officeFloor();
        const at = pointOf(office, live.place);
        this.putPlacing(live, placeAt(office, {
          x: at.x + across.x * right + away.x * up,
          z: at.z + across.y * right + away.y * up,
        }, live.place.turn));
      },
      floor: () => (isOfficePlace(placing.place) ? 'office' : 'lounge'),
      toFloor: floor => {
        const live = current();
        if (!live || (floor === 'office') === isOfficePlace(live.place)) return;
        const place = floor === 'office' ? this.freeOfficePlace(live.footprint, live.place.turn) : { ...this.freePlace(live.footprint), turn: live.place.turn };
        if (place) this.putPlacing(live, place);
      },
    };
  }

  /** Ends placing; the thing goes back where it stood, or away. */
  stopPlacing(): void {
    const placing = this.placing;
    if (!placing) return;
    this.placing = null;
    placing.object.removeFromParent();
    this.releaseParts(placing.object, placing.materials);
    this.restoreControls();
    this.setCursor('');
    this.drawThings();
    if (this.disposed) return;
    if (this.focusId) {
      this.turnTo(placing.azimuth, VIEW_ELEVATION, !this.still);
      this.aimAt(this.focusId, !this.still);
    } else {
      this.showRoom(placing.azimuth);
    }
  }

  // --- the lounge and its things ------------------------------------------------------------------

  /** The room's floor as drawn: the desks' floor, and the lounge beside it while it is drawn. */
  private shownBounds(): Bounds {
    const b = this.floorBounds(this.layout);
    return this.loungeShown ? { ...b, maxX: b.maxX + LOUNGE_WIDTH } : b;
  }

  /** The desks' floor as a thing for the office sees it, made again with the plan. */
  private officeFloor(): OfficeFloor {
    if (this.officeFloorFor?.plan !== this.plan) this.officeFloorFor = { plan: this.plan, floor: officeFloorOf(this.plan) };
    return this.officeFloorFor.floor;
  }

  /** What stands among the desks as drawn, the thing being moved left out. */
  private officeCovers(): Bounds[] {
    return [...this.drawnThings.values()].filter(drawn => isOfficePlace(drawn.place) && !drawn.carried).map(drawn => coverOf(drawn.place, drawn.footprint));
  }

  /** A context to build a thing with; what it makes its own goes into `owned`. */
  private thingContext(owned: THREE.Material[]): RoomItemContext {
    return {
      palette: this.palette,
      materials: this.materials,
      geometries: this.geometries,
      own: material => {
        owned.push(material);
        return this.materials.own(material);
      },
    };
  }

  /** Lets go of what only one thing used. */
  private releaseParts(object: THREE.Object3D, materials: THREE.Material[]): void {
    this.disposeOwnGeometries(object);
    for (const material of materials) this.materials.release(material);
    materials.length = 0;
  }

  /**
   * Whether the room needs the lounge (something stands there, or the thing being placed is put there)
   * and the floor in front of the last row (something among the desks reaches past the front of the
   * desks' floor as it is without it, by the server's place, or the thing being placed is put there).
   * Only then is the office drawn bigger.
   */
  private floorNeeds(): { lounge: boolean; front: boolean } {
    const base = this.officeFloor().depth - (this.frontRoom ? FRONT_ROOM : 0);
    const standing = [...this.drawnThings.values()];
    const placing = this.placing;
    const wanted = placing?.wanted ?? null;
    // With a thing in the user's hands all the floor it may be put on is there, and no floor goes away
    // from under someone who walks on it.
    const width = this.officeFloor().width;
    const carrying = this.roaming.carrying;
    const inLounge = this.loungeShown && this.roaming.anyoneIn({ minX: width, maxX: width + LOUNGE_WIDTH, minZ: 0, maxZ: LOUNGE_DEPTH });
    const inFront = this.frontRoom && this.roaming.anyoneIn({ minX: 0, maxX: width, minZ: base - 0.4, maxZ: base + FRONT_ROOM });
    return {
      lounge: carrying || inLounge || standing.some(drawn => !isOfficePlace(drawn.kept)) || (wanted !== null && !isOfficePlace(wanted)),
      front: carrying || inFront || standing.some(drawn => reachesPast(base, drawn.kept, drawn.footprint))
        || (placing !== null && wanted !== null && reachesPast(base, wanted, placing.footprint)),
    };
  }

  /** The lounge and the floor in front of the last row drawn again when what needs them changed. */
  private fitFloor(): void {
    const need = this.floorNeeds();
    if (need.lounge !== this.loungeShown || need.front !== this.frontRoom) this.drawThings();
  }

  /**
   * Draws the office's things as the server sent them, in the lounge or among the desks, and the lounge
   * and the floor in front of the last row while something needs them ({@link floorNeeds}). Among the
   * desks each stands at the free spot nearest its place, in the order they were bought, so every
   * computer draws them alike.
   */
  private drawThings(): void {
    if (this.disposed) return;
    const moving = this.placing?.request.id;
    const placed = this.things.map(thing => this.thingNow(thing))
      .filter(thing => thing.id !== moving && thing.place && roomItemSlot(thing.item)).sort((a, b) => a.id - b.id);
    const carried = this.roaming.carried();
    // Built first, for their footprints; the floor they need decided next, then where they stand on it.
    const standing: DrawnThing[] = [];
    const keep = new Set<number>();
    for (const thing of placed) {
      if (!thing.place) continue;
      let drawn = this.drawnThings.get(thing.id);
      if (drawn && drawn.item !== thing.item) {
        drawn.object.removeFromParent();
        this.releaseParts(drawn.object, drawn.materials);
        drawn = undefined;
      }
      if (!drawn) {
        const materials: THREE.Material[] = [];
        const part = buildRoomItem(thing.item, this.thingContext(materials));
        if (!part) continue;
        const object = new THREE.Group();
        object.add(part.object);
        drawn = { item: thing.item, object, part, materials, footprint: footprintOf(part.object), place: thing.place, kept: thing.place, height: heightOf(part.object), carried: false };
        this.thingFootprints.set(thing.item, drawn.footprint);
        this.drawnThings.set(thing.id, drawn);
        this.lounge.add(object);
      }
      drawn.kept = thing.place;
      drawn.carried = carried.has(thing.id);
      drawn.part.setOn?.(!thing.off);
      keep.add(thing.id);
      standing.push(drawn);
    }
    for (const [id, drawn] of this.drawnThings) {
      if (keep.has(id)) continue;
      drawn.object.removeFromParent();
      this.releaseParts(drawn.object, drawn.materials);
      this.drawnThings.delete(id);
    }
    // Places among the desks count from the back wall, so nothing that stands moves as the floor grows.
    const need = this.floorNeeds();
    if (need.lounge !== this.loungeShown || need.front !== this.frontRoom) {
      this.loungeShown = need.lounge;
      if (need.front !== this.frontRoom) {
        this.frontRoom = need.front;
        this.plan = floorPlan(this.layout, this.floorBounds(this.layout), this.music !== null);
      }
      this.buildRoom();
      this.reframe();
    }
    const floor = this.floorBounds(this.layout);
    this.lounge.position.set(floor.maxX, 0, floor.minZ);
    const office = this.officeFloor();
    const covers: Bounds[] = [];
    for (const drawn of standing) {
      // One in someone's hands goes where they go, and leaves its spot free.
      if (drawn.carried) continue;
      const kept = drawn.kept;
      let place: RoomPlace;
      if (isOfficePlace(kept)) {
        place = settleOffice(office, kept, drawn.footprint, covers) ?? kept;
        covers.push(coverOf(place, drawn.footprint));
      } else {
        place = clampRoomPlace(kept, drawn.footprint);
      }
      drawn.place = place;
      const at = pointOf(office, place);
      drawn.object.position.set(at.x, 0, at.z);
      drawn.object.rotation.y = place.turn;
    }
    this.targets = null;
    this.roamRoom = null;
    this.catGround = null;
    this.standBowls();
    this.pickables = [
      ...this.roomPickables,
      ...[...this.drawnThings].map(([id, drawn]) => ({ object: drawn.object, target: `item.${id}`, thing: id })),
    ];
    // The snow keeps off what stands among the desks.
    this.refreshSnow();
    this.writeBoards();
    this.schedule(true);
  }

  /** The room framed again after it changed size, and the camera back on what it was looking at. */
  private reframe(): void {
    if (this.placing?.drag) {
      this.placing.reframe = true;
      return;
    }
    this.fitted = false;
    this.fit();
    const arranged = this.arranging && this.seated.get(this.arranging.id);
    if (this.placing) this.aimLounge(false);
    else if (arranged) this.aimArranging(arranged, false);
    else if (this.focusId) this.aimAt(this.focusId, false);
  }

  /** Builds the model of the thing being placed, with a ring around its foot. */
  private buildGhost(placing: Placing): void {
    const part = buildRoomItem(placing.request.item, this.thingContext(placing.materials));
    if (!part) return;
    placing.part = part;
    placing.object = new THREE.Group();
    placing.object.add(part.object);
    placing.footprint = footprintOf(part.object);
    this.thingFootprints.set(placing.request.item, placing.footprint);
    const f = placing.footprint;
    const material = this.materials.own(new THREE.MeshBasicMaterial({ color: '#ffcf4d', transparent: true, opacity: 0.9, depthWrite: false }));
    placing.materials.push(material);
    const ring = new THREE.Mesh(this.geometries.get('placeRing', () => new THREE.RingGeometry(0.9, 1, 48)), material);
    ring.rotation.x = -Math.PI / 2;
    ring.position.set((f.minX + f.maxX) / 2, 0.015, (f.minZ + f.maxZ) / 2);
    ring.scale.set(Math.max(0.2, (f.maxX - f.minX) / 2 + 0.1), Math.max(0.2, (f.maxZ - f.minZ) / 2 + 0.1), 1);
    ring.renderOrder = 2;
    placing.object.add(ring);
    this.lounge.add(placing.object);
  }

  /**
   * Stands the thing being placed at `place`: inside the lounge, or among the desks at the free spot
   * nearest it (where it was, when none is near), and tells the page. Put in the lounge or past the
   * front of the desks' floor, the room grows first.
   */
  private putPlacing(placing: Placing, place: RoomPlace): void {
    placing.wanted = place;
    this.fitFloor();
    const office = this.officeFloor();
    const next = isOfficePlace(place) ? settleOffice(office, place, placing.footprint, this.officeCovers()) : clampRoomPlace(place, placing.footprint);
    if (!next) return;
    placing.place = next;
    const at = pointOf(office, next);
    placing.object.position.set(at.x, 0, at.z);
    placing.object.rotation.y = next.turn;
    placing.listener.change?.({ ...next });
    this.schedule(true);
  }

  /** A spot in the lounge clear of the things standing there, nearest its middle. */
  private freePlace(footprint: Footprint): RoomPlace {
    const reach = Math.hypot(footprint.maxX - footprint.minX, footprint.maxZ - footprint.minZ) / 2;
    const taken = [...this.drawnThings.values()].filter(drawn => !isOfficePlace(drawn.place)).map(drawn => ({
      x: drawn.object.position.x,
      z: drawn.object.position.z,
      r: Math.hypot(drawn.footprint.maxX - drawn.footprint.minX, drawn.footprint.maxZ - drawn.footprint.minZ) / 2,
    }));
    const spots: Point[] = [];
    for (let x = 0.6; x < LOUNGE_WIDTH; x += 0.6) for (let z = 0.6; z < LOUNGE_DEPTH; z += 0.6) spots.push({ x, z });
    const middle = { x: LOUNGE_WIDTH / 2, z: LOUNGE_DEPTH / 2 };
    spots.sort((a, b) => Math.hypot(a.x - middle.x, a.z - middle.z) - Math.hypot(b.x - middle.x, b.z - middle.z));
    const free = spots.find(spot => taken.every(t => Math.hypot(spot.x - t.x, spot.z - t.z) >= (t.r + reach) * 0.8));
    return { ...(free ?? middle), turn: 0 };
  }

  /**
   * A free spot among the desks for a thing turned `turn`, the nearest to the middle of the back wall;
   * when the floor as drawn has none, one on the floor in front of the last row, which the room then
   * grows by; null when that has none either. A search reaches the whole floor, so one is enough.
   */
  private freeOfficePlace(footprint: Footprint, turn: number): RoomPlace | null {
    const covers = this.officeCovers();
    const floors = [this.officeFloor()];
    if (!this.frontRoom) floors.push(officeFloorOf(floorPlan(this.layout, this.floorBounds(this.layout, true), this.music !== null)));
    for (const office of floors) {
      const place = settleOffice(office, { x: office.width / 2, z: 0.4, turn, floor: 'office' }, footprint, covers);
      if (place) return place;
    }
    return null;
  }

  /** The camera on the floor a thing may stand on, the desks' and the lounge's, from the side the room was seen from. */
  private aimLounge(glide: boolean): void {
    const box = this.shownBounds();
    const azimuth = this.turnGoal?.azimuth ?? this.azimuth;
    this.turnTo(azimuth, VIEW_ELEVATION, glide);
    const frame = this.frameOf(box, azimuth, VIEW_ELEVATION);
    const zoom = Math.max(this.controls.minZoom, Math.min(
      (this.camera.right - this.camera.left) / frame.width,
      (this.camera.top - this.camera.bottom) / frame.height,
    ));
    this.controls.maxZoom = Math.max(this.closest(), zoom);
    this.focusGoal = { target: frame.target, zoom };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  // --- walking about freely ---------------------------------------------------------------------------

  /** The user's own seat, when they are in the room. */
  private me(): Seated | null {
    for (const seat of this.seated.values()) if (seat.person.you) return seat;
    return null;
  }

  private roamFigure(seat: Seated) {
    return { id: seat.person.id, home: seat.home, follower: seat.follower, character: seat.character };
  }

  /** What Roaming.ts asks of the room, in the office's own floor coordinates (from the left and the back wall). */
  private roamHost(): RoamHost {
    const origin = { x: 0, z: 0 };
    const width = () => this.officeFloor().width;
    return {
      scene: this.scene,
      origin: () => {
        const floor = this.floorBounds(this.layout);
        origin.x = floor.minX;
        origin.z = floor.minZ;
        return origin;
      },
      floor: () => this.walkable().floor,
      places: () => [...this.walkable().places, ...this.peoplePlaces()],
      figure: id => {
        const seat = this.seated.get(id);
        return seat ? this.roamFigure(seat) : null;
      },
      mine: () => this.me()?.person.id ?? null,
      outside: azimuth => this.outsideView(azimuth),
      aspect: () => Math.max(1, this.container.clientWidth) / Math.max(1, this.container.clientHeight),
      thing: id => {
        const drawn = this.drawnThings.get(id);
        return drawn ? { item: drawn.item, footprint: drawn.footprint, turn: drawn.object.rotation.y } : null;
      },
      mayCarry: id => {
        const thing = this.things.find(t => t.id === id);
        // Not a table people play on.
        return !!thing?.place && (this.carryAll || thing.owner === this.me()?.person.id) && !this.foosball.some(match => match.table === id);
      },
      moveThing: (id, at) => {
        const drawn = this.drawnThings.get(id);
        if (!drawn) return;
        drawn.object.position.set(at.x - width(), at.y, at.z);
        drawn.object.rotation.y = at.turn;
      },
      tipThing: (id, tip) => {
        const drawn = this.drawnThings.get(id);
        if (drawn) drawn.part.object.rotation.x = tip;
      },
      settle: (id, at, turn, most) => {
        const drawn = this.drawnThings.get(id);
        if (!drawn) return null;
        const office = this.officeFloor();
        const wanted = placeAt(office, { x: at.x - office.width, z: at.z }, turn);
        // The nearest of what the desks' floor and the lounge offer: the way between them takes nothing itself.
        const places: (RoomPlace | null)[] = [];
        const base = ITEM_BASES[drawn.item] ?? drawn.footprint;
        const covers = liesFlat(drawn.item) ? [] : this.loungeCovers();
        const beside = settleLounge({ x: at.x - office.width, z: at.z, turn }, drawn.footprint, base, covers, 1.2);
        if (!isOfficePlace(wanted) || fitsLounge(beside, base, covers)) places.push(beside);
        if (isOfficePlace(wanted)) places.push(settleOffice(office, wanted, drawn.footprint, this.officeCovers(), most));
        let best: { place: RoomPlace; at: Point } | null = null;
        let nearest = most;
        for (const place of places) {
          if (!place) continue;
          const point = pointOf(office, place);
          const spot = { x: point.x + office.width, z: point.z };
          const far = Math.hypot(spot.x - at.x, spot.z - at.z);
          if (far > nearest) continue;
          nearest = far;
          best = { place, at: spot };
        }
        return best;
      },
      redrawThings: () => this.drawThings(),
      put: (id, place) => this.leave(id, { place }, this.roamListener?.put(id, place)),
      toggle: id => this.toggleThing(id),
      open: (target, side) => this.openTarget(target, side),
      refuse: why => this.roamListener?.refuse(why),
      ended: () => {
        const listener = this.roamListener;
        this.roamListener = null;
        this.roaming.onChange = null;
        this.roamPress = null;
        this.prompt.visible = false;
        listener?.end();
      },
    };
  }

  /** The floor of the lounge that is taken: what stands on it and is in nobody's hands. */
  private loungeCovers(): Bounds[] {
    return [...this.drawnThings.values()]
      .filter(drawn => !drawn.carried && !isOfficePlace(drawn.place) && !liesFlat(drawn.item))
      .map(drawn => coverOf(drawn.place, ITEM_BASES[drawn.item] ?? drawn.footprint));
  }

  /** Shows a thing as the user left it until the server's answer is in; then the server's word counts. */
  private leave(id: number, how: { place?: RoomPlace; off?: boolean }, answered: Promise<unknown> | undefined): void {
    const left = { ...this.left.get(id), ...how };
    this.left.set(id, left);
    const done = () => {
      if (this.disposed || this.left.get(id) !== left) return;
      this.left.delete(id);
      this.drawThings();
    };
    void Promise.resolve(answered).then(done, done);
    this.drawThings();
  }

  /** Turns a lamp or the fire on or off, here at once and for everyone through the page. */
  private toggleThing(id: number): void {
    const found = this.things.find(thing => thing.id === id);
    if (!found || !canSwitch(found.item)) return;
    const off = !this.thingNow(found).off;
    this.leave(id, { off }, this.roamListener?.toggle(id, !off));
  }

  /** What the room shows from outside; with an angle, the whole room put back in view from there. */
  private outsideView(azimuth?: number): OutsideView {
    if (azimuth !== undefined) this.showRoom(nearestAngle(VIEW_AZIMUTH, azimuth));
    return {
      target: this.controls.target.clone(),
      azimuth: this.azimuth,
      elevation: this.elevation,
      height: (this.camera.top - this.camera.bottom) / this.camera.zoom,
    };
  }

  /**
   * What a free walk keeps off and what there is to use, as the room is drawn. The chairs are in the
   * way, their owners are not: people walk past each other.
   */
  private walkable(): { floor: RoamFloor; places: UsePlace[] } {
    if (this.roamRoom) return this.roamRoom;
    const b = this.floorBounds(this.layout);
    const width = b.maxX - b.minX;
    const depth = b.maxZ - b.minZ;
    const rooms: Bounds[] = [{ minX: 0, maxX: width, minZ: 0, maxZ: depth }];
    if (this.loungeShown) rooms.push({ minX: width, maxX: width + LOUNGE_WIDTH, minZ: 0, maxZ: LOUNGE_DEPTH });
    const boxOf = (bounds: Bounds): Box => ({
      x: (bounds.minX + bounds.maxX) / 2 - b.minX, z: (bounds.minZ + bounds.maxZ) / 2 - b.minZ, turn: 0,
      minX: (bounds.minX - bounds.maxX) / 2, maxX: (bounds.maxX - bounds.minX) / 2,
      minZ: (bounds.minZ - bounds.maxZ) / 2, maxZ: (bounds.maxZ - bounds.minZ) / 2,
    });
    const boxes = [...this.plan.desks, this.plan.kitchen].map(boxOf);
    const rounds = this.plan.rounds.map(round => ({ x: round.x - b.minX, z: round.z - b.minZ, r: round.r - 0.04 }));
    for (const seat of this.seated.values()) rounds.push({ x: seat.home.chair.x - b.minX, z: seat.home.chair.z - b.minZ, r: 0.24 });
    const places: UsePlace[] = [];
    const add = (target: string, box: Box, rule: UseRule | null, thing?: { id: number; item: string }) => {
      if (rule) places.push({ target, box, rule, thing: thing?.id, item: thing?.item });
    };
    /** Something `w` wide on a wall, its front to the room: the back wall, or the left one with `turn` a quarter. */
    const onWall = (x: number, z: number, turn: number, w: number, deep: number): Box => ({ x, z, turn, minX: -w / 2, maxX: w / 2, minZ: 0, maxZ: deep });
    const round = (x: number, z: number, r: number): Box => ({ x, z, turn: 0, minX: -r, maxX: r, minZ: -r, maxZ: r });

    windowsOf(b, this.loungeShown).forEach((pane, i) => add(`window.${i}`, onWall(pane.x - b.minX, 0, 0, 1.4, 0.05), ruleOf('window')));
    if (this.clock) add('clock', onWall(this.clock.group.position.x - b.minX, 0, 0, 0.4, 0.05), ruleOf('clock'));
    const shelf = this.plan.shelf;
    const shelfBox = onWall(0, (shelf.minZ + shelf.maxZ) / 2 - b.minZ, Math.PI / 2, shelf.maxZ - shelf.minZ, shelf.maxX - shelf.minX);
    boxes.push(shelfBox);
    add('shelf', shelfBox, ruleOf('shelf'));
    // The counter without the fridge beside it.
    const { kitchen } = this.plan;
    add('kitchen', onWall((kitchen.minX + KITCHEN.fridge + kitchen.maxX) / 2 - b.minX, 0, 0, KITCHEN.wide - KITCHEN.fridge, KITCHEN.deep), ruleOf('kitchen'));
    for (const { object, target } of this.roomPickables) {
      const { x, z } = object.position;
      if (target === 'poster') add(target, onWall(x - b.minX, z - b.minZ, Math.PI / 2, 0.7, 0.03), ruleOf(target));
      else if (target === 'jukebox') add(target, { ...onWall(x - b.minX, z - b.minZ, Math.PI / 2, 0.7, 0.3), minZ: -0.25 }, ruleOf(target));
      else if (target === 'cooler') add(target, round(x - b.minX, z - b.minZ, 0.2), ruleOf(target));
      else if (target.startsWith('bowl.')) {
        if (!this.bowls) continue;
        const spot = bowlSpot(this.ground().mat, target === 'bowl.food' ? 'food' : 'water');
        const box: Box = { ...onWall(spot.x - b.minX, 0, 0, BOWL_GAP, 0.44) };
        boxes.push(box);
        add(target, box, ruleOf(target));
      }
      else if (target.startsWith('plant.')) add(target, round(x - b.minX, z - b.minZ, target === 'plant.back' ? 0.32 : 0.26), ruleOf(target));
      else if (target === 'tree') {
        rounds.push({ x: x - b.minX, z: z - b.minZ, r: TREE_REACH });
        add(target, round(x - b.minX, z - b.minZ, TREE_REACH - 0.03), ruleOf(target));
      }
    }
    if (this.gifts !== null) {
      const dock = robotDock(this.plan);
      rounds.push({ x: dock.x - b.minX, z: dock.z - b.minZ, r: 0.26 });
      add('dock', round(dock.x - b.minX, dock.z - b.minZ, 0.24), ruleOf('dock'));
    }
    for (const thing of this.things) {
      const drawn = this.drawnThings.get(thing.id);
      if (!drawn || drawn.carried) continue;
      const stand: Point & { turn: number } = { x: drawn.object.position.x + width, z: drawn.object.position.z, turn: drawn.object.rotation.y };
      const box: Box = { ...stand, ...(ITEM_BASES[thing.item] ?? drawn.footprint) };
      if (!liesFlat(thing.item)) boxes.push(box);
      const cold = thing.item === 'furniture.fireplace' && this.thingNow(thing).off;
      const written = thing.item === WHITEBOARD && this.board ? (this.board.sides ? WRITE_SIDES : WRITE_ON) : null;
      add(`item.${thing.id}`, box, cold ? LIGHT_IT : written ?? ruleOf('item', thing.item), thing);
    }
    const home = this.me()?.home;
    if (home) add('home', round(home.chair.x - b.minX, home.chair.z - b.minZ, 0.22), ruleOf('home'));
    this.roamRoom = { floor: { rooms, boxes, rounds }, places };
    return this.roamRoom;
  }

  /** Everyone else where they are now, for the gifts one can give them. */
  private peoplePlaces(): UsePlace[] {
    const rule = ruleOf('person');
    if (this.gifts === null || !rule) return [];
    const b = this.floorBounds(this.layout);
    return [...this.seated.values()].flatMap(seat => {
      if (seat.person.you || !seat.character.root.visible) return [];
      const { x, z } = seat.follower.pose;
      return [{ target: `person.${seat.person.id}`, rule, box: { x: x - b.minX, z: z - b.minZ, turn: 0, minX: -0.2, maxX: 0.2, minZ: -0.2, maxZ: 0.2 } }];
    });
  }

  /**
   * The user's own figure gets up to walk about: the camera comes in behind it, the keys and clicks walk
   * it, and it uses and carries what stands in the office. With a `target` it goes there first and uses
   * it, or with `carry` takes it up. False while the room is drawn still, or the user is not in it.
   */
  startRoaming(listener: RoamListener, target?: string, carry = false): boolean {
    if (this.disposed || this.still) return false;
    if (!this.roaming.active) {
      this.stopArranging();
      this.stopPlacing();
      this.endSnowPress();
      if (!this.roaming.start(this.now())) return false;
      this.focusId = null;
      this.focusGoal = null;
      this.turnGoal = null;
      this.press = null;
      this.pointAt(null);
      this.setCursor('');
      this.restoreControls();
      const me = this.me();
      if (me) this.anchorLabel(me);
    }
    this.roamListener = listener;
    this.roaming.onChange = state => listener.change(state);
    if (target) this.roaming.use(target, this.now(), carry);
    this.schedule(true);
    return true;
  }

  /** The figure goes back to its desk and the whole room comes back in view. */
  stopRoaming(): void {
    this.roaming.stop();
  }

  /** No figure walks about any more, at once: the room is drawn still, or shows something else alone. */
  private clearRoaming(): void {
    const seen = this.roaming.view !== null;
    this.roaming.clear();
    this.prompt.visible = false;
    if (!seen) return;
    this.restoreControls();
    this.updateWalls();
    this.drawThings();
  }

  /** What the page asks of the user's walk; each does nothing while there is none. */
  readonly walk = {
    key: (code: string, down: boolean) => this.roaming.key(code, down, this.now()),
    run: (on: boolean) => this.roaming.setRun(on),
    release: () => this.roaming.releaseKeys(),
    use: () => this.roaming.useNear(this.now()),
    useTarget: (target: string) => this.roaming.use(target, this.now()),
    pickUp: (id?: number) => this.roaming.pickUp(this.now(), id),
    putDown: () => this.roaming.putDown(),
    letGo: () => this.roaming.cancelCarry(),
    turnCarried: (direction: 1 | -1) => this.roaming.turnCarried(direction, this.now()),
    emote: (kind: Emote) => this.roaming.emote(kind, this.now()),
    back: () => this.roaming.back(this.now()),
  };

  /** Where the user's figure is, for the server to pass on; null while it does not walk about. */
  roamPose(): RoamPose | null {
    return this.roaming.sent();
  }

  /** How often the server is worth asking: the user's figure moves, someone else's does, or neither. */
  roamPace(): 'mine' | 'others' | 'quiet' {
    return this.roaming.moving ? 'mine' : this.roaming.othersMove() ? 'others' : 'quiet';
  }

  /** Everyone who walks about, as the server lists them, and its clock when it did (ms). */
  setRoamers(roamers: readonly Roamer[], nowMs?: number): void {
    if (this.disposed || this.still) return;
    const before = this.roaming.othersCount;
    this.roaming.setRoamers(roamers, nowMs);
    if (before !== this.roaming.othersCount) for (const seat of this.seated.values()) this.anchorLabel(seat);
    this.schedule();
  }

  /** Whether everyone may carry the office's things to another place, not only who bought them. */
  setCarryAll(all: boolean): void {
    this.carryAll = all;
  }

  /** What is written over what is in reach: a key and what it does, a line each; empty for nothing. */
  setPrompt(lines: readonly { key: string; text: string }[]): void {
    this.prompt.element.replaceChildren(...lines.map(({ key, text }) => {
      const line = document.createElement('div');
      line.className = 'office-prompt-line';
      const cap = document.createElement('kbd');
      cap.textContent = key;
      line.append(cap, text);
      return line;
    }));
  }

  /** One frame of everyone who walks about, before the figures are drawn. */
  private stepRoaming(now: number, delta: number): void {
    for (const [id, drawn] of this.drawnThings) if (drawn.item === 'seating.rocking' && drawn.part.object.rotation.x !== 0) this.untip(id);
    const seen = this.roaming.view !== null;
    this.roaming.step(now, delta);
    if (seen || this.roaming.view) {
      this.updateWalls();
      if (!this.roaming.view) {
        this.restoreControls();
        // The lounge or the floor in front may be there for the walk only.
        this.fitFloor();
        this.dirty = true;
      }
    }
    const near = this.roaming.nearPlace();
    this.prompt.visible = near !== null && this.prompt.element.childElementCount > 0;
    if (near) {
      const b = this.floorBounds(this.layout);
      this.prompt.position.set(near.box.x + b.minX, this.promptHeight(near), near.box.z + b.minZ);
    }
  }

  /** Finds what hides the user's figure from the camera behind it; nothing does while the room is seen from outside. */
  private lookPast(camera: THREE.Camera, delta: number): void {
    const me = this.roaming.view ? this.me() : null;
    if (!me) {
      this.seeThrough.clear();
      return;
    }
    this.seeThrough.look(delta, camera, me.character.root.position, () => [
      ...[...this.drawnThings.values()].filter(drawn => !drawn.carried).map(drawn => drawn.object),
      ...this.roomPickables.map(({ object }) => object),
      ...[...this.seated.values()].filter(seat => seat !== me).map(seat => seat.character.root),
    ]);
  }

  private untip(id: number): void {
    const drawn = this.drawnThings.get(id);
    if (drawn) drawn.part.object.rotation.x = 0;
  }

  /** How high over the floor the prompt for a place stands: over it, and never out of sight. */
  private promptHeight(place: UsePlace): number {
    const own = place.thing === undefined ? undefined : this.drawnThings.get(place.thing)?.height;
    const name = place.target.split('.')[0];
    return Math.min(1.95, (own ?? PROMPT_HEIGHTS[name] ?? 1.3) + 0.12);
  }

  /** A click while walking about: goes to what was clicked and uses it, or walks there. */
  private roamClick(x: number, y: number): void {
    const now = this.now();
    const snowman = this.snowmanUnder(x, y);
    // Nobody walks out into the garden: a snowman is dressed from here.
    if (snowman) {
      this.openSnowmanMenu(snowman.id, x, y);
      return;
    }
    const found = this.pickableAt(x, y);
    if (found && this.strokeCat(found.target)) return;
    if (found && (this.roaming.use(found.target, now, false, found.side) || ruleOf(found.target) !== null)) return;
    const point = this.floorAt(x, y);
    if (!point) return;
    const b = this.shownBounds();
    if (point.x < b.minX || point.x > b.maxX || point.z < b.minZ || point.z > b.maxZ) return;
    this.roaming.walkTo({ x: point.x - b.minX, z: point.z - b.minZ }, now);
  }

  /** Tells the page of a target, or one face of it, as if it was clicked, where it shows on the page. */
  private openTarget(target: string, side?: BoardSide): void {
    const place = [...this.walkable().places, ...this.peoplePlaces()].find(p => p.target === target);
    if (!place) return;
    const b = this.floorBounds(this.layout);
    const camera = this.roaming.camera ?? this.camera;
    const at = new THREE.Vector3(place.box.x + b.minX, this.promptHeight(place) * 0.8, place.box.z + b.minZ).project(camera);
    const rect = this.renderer.domElement.getBoundingClientRect();
    const x = rect.left + ((THREE.MathUtils.clamp(at.x, -0.9, 0.9) + 1) / 2) * rect.width;
    const y = rect.top + ((1 - THREE.MathUtils.clamp(at.y, -0.9, 0.9)) / 2) * rect.height;
    const [name, id = ''] = [target.split('.')[0], target.slice(target.indexOf('.') + 1)];
    const thing = place.thing === undefined ? null : this.things.find(t => t.id === place.thing) ?? null;
    this.onPick?.({
      target, act: actOf(target), thing, x, y, walked: true, side,
      person: name === 'person' ? this.seated.get(id)?.person ?? null : null,
    });
  }

  // --- clicks ----------------------------------------------------------------------------------------

  private setCursor(cursor: string): void {
    if (this.arranging) return;
    this.renderer.domElement.style.cursor = cursor;
  }

  /** Points the raycaster from the camera through a point of the page. */
  private aim(clientX: number, clientY: number): void {
    const rect = this.renderer.domElement.getBoundingClientRect();
    const ndc = new THREE.Vector2(
      ((clientX - rect.left) / Math.max(1, rect.width)) * 2 - 1,
      -((clientY - rect.top) / Math.max(1, rect.height)) * 2 + 1,
    );
    this.raycaster.setFromCamera(ndc, this.roaming.camera ?? this.camera);
  }

  /** What can be clicked under a point of the page, if anything. */
  private pickableAt(clientX: number, clientY: number): Omit<RoomPick, 'x' | 'y'> | null {
    // Everyone else's figure too, for the gifts one can send them, while the office has gifts.
    const people = this.gifts === null ? [] : [...this.seated.values()]
      .filter(seat => !seat.person.you)
      .map((seat): Pickable => ({ object: seat.character.root, target: `person.${seat.person.id}` }));
    // What the user put on their own desk, to take it off there; not while a click walks them somewhere.
    const own = this.roaming.active ? [] : [...this.seated.values()]
      .filter(seat => seat.person.you)
      .flatMap(seat => boughtParts(seat.desk, seat.person.desk))
      .map(({ key, item, object }): Pickable => ({ object, target: `desk.${key}`, desk: { slot: key, item } }));
    const cats = [...this.cats].map(([id, { figure }]): Pickable => ({ object: figure.root, target: `cat.${id}` }));
    const shown = [...this.pickables, ...people, ...own, ...cats].filter(pickable => drawnInScene(pickable.object));
    if (shown.length === 0) return null;
    this.aim(clientX, clientY);
    for (const hit of this.raycaster.intersectObjects(shown.map(pickable => pickable.object), true)) {
      if (!drawnInScene(hit.object)) continue;
      const found = shown.find(pickable => isWithin(hit.object, pickable.object));
      if (!found) continue;
      if (found.target.startsWith('person.')) {
        const person = this.seated.get(found.target.slice('person.'.length))?.person ?? null;
        return { target: found.target, act: null, thing: null, person };
      }
      if (found.desk) return { target: found.target, act: null, thing: null, desk: found.desk };
      const thing = found.thing !== undefined ? this.things.find(t => t.id === found.thing) ?? null : null;
      const act = thing ? (canWater(thing.item) ? 'water' : null) : actOf(found.target);
      return { target: found.target, act, thing, side: thing?.item === WHITEBOARD ? this.faceAt(thing.id, hit.point) : undefined };
    }
    return null;
  }

  /** The face of a thing a point of the room is on: a thing's front looks along its own +z. */
  private faceAt(id: number, point: THREE.Vector3): BoardSide | undefined {
    const object = this.drawnThings.get(id)?.object;
    return object && (object.worldToLocal(point.clone()).z >= 0 ? 'front' : 'back');
  }

  /** Where a point of the page falls on the floor, in the room's coordinates. */
  private floorAt(clientX: number, clientY: number): Point | null {
    this.aim(clientX, clientY);
    const hit = this.raycaster.ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), 0), new THREE.Vector3());
    return hit ? { x: hit.x, z: hit.z } : null;
  }

  /** Where a point of the page falls on the floor, in the lounge's own coordinates (the desks' floor left of it). */
  private loungeAt(clientX: number, clientY: number): Point | null {
    const hit = this.floorAt(clientX, clientY);
    if (!hit) return null;
    const floor = this.floorBounds(this.layout);
    return { x: hit.x - floor.maxX, z: hit.z - floor.minZ };
  }

  /** Where a point of the page falls on the garden's snow, in the room's coordinates; null behind a wall. */
  private snowPointAt(clientX: number, clientY: number): Point | null {
    const garden = this.garden;
    if (!garden) return null;
    this.aim(clientX, clientY);
    const { ray } = this.raycaster;
    const at = (height: number) => ray.intersectPlane(new THREE.Plane(new THREE.Vector3(0, 1, 0), -height), new THREE.Vector3());
    // The snow lies in soft waves: from its height on average to its height there.
    const first = at(SNOW_LEVEL);
    const hit = first && at(groundAt(garden, first));
    if (!hit || this.isWalledOff(ray.origin.distanceTo(hit))) return null;
    return { x: hit.x, z: hit.z };
  }

  /** Whether a wall that is drawn stands nearer than `distance` where the raycaster points. */
  private isWalledOff(distance: number): boolean {
    const drawn = this.walls.filter(wall => wall.group.visible).map(wall => wall.group.children[0]);
    return this.raycaster.intersectObjects(drawn, false).some(hit => hit.distance < distance);
  }

  /** The snowman under a point of the page, while the server keeps snowmen. */
  private snowmanUnder(clientX: number, clientY: number): Snowman | null {
    if (!this.snowField || this.snowmen === null) return null;
    this.aim(clientX, clientY);
    const found = this.snowField.snowmanAt(this.raycaster);
    return found && !this.isWalledOff(found.distance) ? found.snowman : null;
  }

  /**
   * A press that may be on a snowman or on the garden's snow, while the server keeps snowmen. On a
   * snowman the room does not pan: dragged, the snowman moves (onto another, it goes on top); held, its
   * menu opens. On the snow it pans as ever, but held still a moment it starts rolling a ball there.
   */
  private pressSnow(event: PointerEvent): void {
    this.endSnowPress();
    const field = this.snowField;
    if (!field || this.snowmen === null || !this.onSnowman) return;
    const base = { pointer: event.pointerId, x: event.clientX, y: event.clientY, moved: false, menu: false };
    const snowman = this.snowmanUnder(event.clientX, event.clientY);
    if (snowman) {
      this.controls.enabled = false;
      this.press = null;
      this.capture(event.pointerId);
      const timer = window.setTimeout(() => this.holdSnowman(), HOLD_MENU_MS);
      const grab = this.snowPointAt(event.clientX, event.clientY) ?? { x: 0, z: 0 };
      this.snowPress = { ...base, kind: 'snowman', id: snowman.id, point: grab, timer };
      return;
    }
    if (this.pickableAt(event.clientX, event.clientY)) return;
    const point = this.snowPointAt(event.clientX, event.clientY);
    if (!point || !field.canRoll(point)) return;
    const timer = window.setTimeout(() => this.beginRolling(), HOLD_ROLL_MS);
    this.snowPress = { ...base, kind: 'roll', id: 0, point, timer };
  }

  /** Held still on the snow: a ball starts there and grows while the button stays down. */
  private beginRolling(): void {
    const press = this.snowPress;
    const field = this.snowField;
    if (this.disposed || !press || press.kind !== 'roll' || press.moved || !field) return;
    this.controls.enabled = false;
    this.press = null;
    this.capture(press.pointer);
    field.startBall(press.point);
    this.rolling = { pointer: press.pointer, started: performance.now() };
    window.addEventListener('keydown', this.onSnowKey);
    this.setCursor('grabbing');
    this.schedule(true);
  }

  /** Held still on a snowman: its menu opens (eyes, nose, scarf, hat). */
  private holdSnowman(): void {
    const press = this.snowPress;
    if (this.disposed || !press || press.kind !== 'snowman' || press.moved) return;
    press.menu = true;
    this.openSnowmanMenu(press.id, press.x, press.y);
  }

  private openSnowmanMenu(id: number, x: number, y: number): void {
    const snowman = this.snowmen?.find(found => found.id === id);
    if (snowman) this.onPick?.({ target: `snowman.${id}`, act: null, thing: null, snowman, x, y });
  }

  /** The ball grows by how long it has been rolled. */
  private growBall(): void {
    if (this.rolling) this.snowField?.growBall((performance.now() - this.rolling.started) / 1000);
  }

  /** Moves what a press on the snow holds; true when the press is the snow's, not the room's. */
  private moveSnow(event: PointerEvent): boolean {
    const press = this.snowPress;
    if (!press || press.pointer !== event.pointerId) return false;
    if (this.rolling) return true;
    if (!press.moved && Math.hypot(event.clientX - press.x, event.clientY - press.y) > CLICK_SLOP) {
      press.moved = true;
      window.clearTimeout(press.timer);
      // On the snow, a press that moves pans the room.
      if (press.kind === 'roll') {
        this.snowPress = null;
        return false;
      }
      if (!press.menu) {
        this.snowField?.startDrag(press.id, press.point);
        this.setCursor('grabbing');
      }
    }
    if (press.moved && !press.menu) {
      const point = this.snowPointAt(event.clientX, event.clientY);
      if (point) this.snowField?.dragTo(point);
      this.schedule(true);
    }
    return press.kind === 'snowman';
  }

  /** Lets go of what a press on the snow holds; true when the press was the snow's, not the room's. */
  private releaseSnow(event: PointerEvent): boolean {
    const press = this.snowPress;
    if (!press || press.pointer !== event.pointerId) return false;
    window.clearTimeout(press.timer);
    this.snowPress = null;
    if (this.rolling) {
      this.growBall();
      const roll = this.snowField?.endBall() ?? null;
      this.stopRolling();
      this.restoreControls();
      if (roll) this.onSnowman?.({ action: 'roll', ...roll });
      this.schedule(true);
      return true;
    }
    // A click on the snow is a click in the room, as anywhere else.
    if (press.kind === 'roll') return false;
    this.restoreControls();
    this.setCursor('');
    if (press.moved && !press.menu) {
      const action = this.snowField?.drop() ?? null;
      if (action) this.onSnowman?.(action);
    } else if (!press.menu) {
      this.openSnowmanMenu(press.id, event.clientX, event.clientY);
    }
    this.schedule(true);
    return true;
  }

  /** Whatever a press on the snow holds goes back: the ball being rolled is dropped, the snowman dragged goes back. */
  private endSnowPress(): void {
    const press = this.snowPress;
    const rolling = this.rolling !== null;
    if (press) window.clearTimeout(press.timer);
    this.snowPress = null;
    if (rolling) {
      this.snowField?.dropBall();
      this.stopRolling();
    }
    if (this.snowField?.dragging) this.snowField.cancelDrag();
    if (rolling || press?.kind === 'snowman') {
      this.restoreControls();
      this.setCursor('');
      this.schedule(true);
    }
  }

  /** Keeps the pointer's moves and its release on the room while something is held; a pointer that is gone already is let be. */
  private capture(pointer: number): void {
    try {
      this.renderer.domElement.setPointerCapture?.(pointer);
    } catch {
      // Released before the hold began: its release has come already, or comes elsewhere.
    }
  }

  private stopRolling(): void {
    this.rolling = null;
    window.removeEventListener('keydown', this.onSnowKey);
  }

  /** The room pans and turns again, unless a desk is arranged or a thing placed. */
  private restoreControls(): void {
    if (!this.disposed) this.controls.enabled = !this.arranging && !this.placing && !this.roaming.view;
  }

  /** Escape lets go of the ball being rolled. */
  private readonly onSnowKey = (event: KeyboardEvent) => {
    if (event.key !== 'Escape' || !this.rolling) return;
    event.preventDefault();
    event.stopPropagation();
    this.endSnowPress();
  };

  private readonly onPointerDown = (event: PointerEvent) => {
    const placing = this.placing;
    if (placing) {
      if (event.button !== 0) return;
      const point = this.loungeAt(event.clientX, event.clientY);
      const office = this.officeFloor();
      if (!point || point.x < -office.width - 0.6 || point.x > LOUNGE_WIDTH + 0.6 || point.z < -0.6
        || point.z > Math.max(LOUNGE_DEPTH, office.depth) + 0.6) return;
      // Taken by the thing itself it keeps where it was held; elsewhere on the floor it comes there.
      const at = pointOf(office, placing.place);
      const held = onFootprint(point, { ...at, turn: placing.place.turn }, placing.footprint);
      placing.drag = { pointer: event.pointerId, dx: held ? at.x - point.x : 0, dz: held ? at.z - point.z : 0 };
      this.renderer.domElement.setPointerCapture?.(event.pointerId);
      if (!held) this.putPlacing(placing, placeAt(office, point, placing.place.turn));
      return;
    }
    if (this.roaming.view) {
      this.roamPress = { x: event.clientX, y: event.clientY, pointer: event.pointerId, button: event.button, moved: false };
      this.capture(event.pointerId);
      return;
    }
    this.press = event.button === 0 && !this.arranging
      ? { x: event.clientX, y: event.clientY, at: performance.now(), pointer: event.pointerId }
      : null;
    if (this.press) this.pressSnow(event);
  };

  /** Whose figure or desk is under a point of the page, the user's own and the visitor included. */
  private personUnder(clientX: number, clientY: number): string | null {
    const people = [...this.seated.values()].map(seat => ({ id: seat.person.id, object: seat.group as THREE.Object3D }));
    if (this.visitor) people.push({ id: VISITOR_ID, object: this.visitor.character.root });
    const shown = people.filter(({ object }) => drawnInScene(object));
    if (shown.length === 0) return null;
    this.aim(clientX, clientY);
    for (const hit of this.raycaster.intersectObjects(shown.map(({ object }) => object), true)) {
      if (!drawnInScene(hit.object)) continue;
      return shown.find(({ object }) => isWithin(hit.object, object))?.id ?? null;
    }
    return null;
  }

  private pointAt(id: string | null): void {
    if (id === this.pointedAt) return;
    this.pointedAt = id;
    this.showNames();
  }

  /**
   * Over each figure stands only the dot of its state: a room full of names hides the room. The name
   * shows while the pointer is on the figure, its desk or the dot (`office.css`), and while they talk.
   */
  private showNames(): void {
    const show = (id: string, label: HTMLElement) => {
      label.classList.toggle('office-name-shown', id === this.pointedAt || this.bubbles.talks(id));
    };
    for (const seat of this.seated.values()) show(seat.person.id, seat.label);
    if (this.visitor) show(VISITOR_ID, this.visitor.labelObject.element);
  }

  private readonly onPointerMove = (event: PointerEvent) => {
    const placing = this.placing;
    if (placing) {
      if (!placing.drag || placing.drag.pointer !== event.pointerId) return;
      const point = this.loungeAt(event.clientX, event.clientY);
      if (point) this.putPlacing(placing, placeAt(this.officeFloor(), { x: point.x + placing.drag.dx, z: point.z + placing.drag.dz }, placing.place.turn));
      return;
    }
    const walking = this.roamPress;
    if (walking && walking.pointer === event.pointerId) {
      if (!walking.moved && Math.hypot(event.clientX - walking.x, event.clientY - walking.y) <= CLICK_SLOP) return;
      if (!walking.moved) this.setCursor('grabbing');
      this.roaming.view?.drag(event.clientX - walking.x, event.clientY - walking.y);
      Object.assign(walking, { x: event.clientX, y: event.clientY, moved: true });
      return;
    }
    if (this.moveSnow(event)) return;
    if (this.arranging || event.buttons !== 0) return;
    this.pointAt(this.personUnder(event.clientX, event.clientY));
    this.setCursor(this.pickableAt(event.clientX, event.clientY) || this.snowmanUnder(event.clientX, event.clientY) ? 'pointer' : '');
  };

  private readonly onPointerUp = (event: PointerEvent) => {
    const placing = this.placing;
    if (placing) {
      if (placing.drag?.pointer === event.pointerId) this.endDrag(placing);
      return;
    }
    const walking = this.roamPress;
    if (walking) {
      if (walking.pointer !== event.pointerId) return;
      this.roamPress = null;
      this.setCursor('');
      if (!walking.moved && walking.button === 0 && this.roaming.active) this.roamClick(event.clientX, event.clientY);
      return;
    }
    if (this.releaseSnow(event)) {
      this.press = null;
      return;
    }
    const press = this.press;
    this.press = null;
    if (!press || press.pointer !== event.pointerId || this.arranging) return;
    if (Math.hypot(event.clientX - press.x, event.clientY - press.y) > CLICK_SLOP || performance.now() - press.at > CLICK_MS) return;
    const found = this.pickableAt(event.clientX, event.clientY);
    if (found && this.strokeCat(found.target)) return;
    this.onPick?.(found ? { ...found, x: event.clientX, y: event.clientY } : null);
  };

  private readonly onPointerCancel = () => {
    this.press = null;
    this.roamPress = null;
    this.endSnowPress();
    if (this.placing) this.endDrag(this.placing);
  };

  /** A drag of the thing being placed ends; a room that grew or shrank under it is framed again now. */
  private endDrag(placing: Placing): void {
    placing.drag = null;
    if (!placing.reframe) return;
    placing.reframe = false;
    this.reframe();
  }

  private readonly onPointerLeave = () => {
    this.pointAt(null);
    if (!this.placing) this.setCursor('');
  };

  /** The right button turns the view; it opens no menu of the web view's. */
  private readonly onContextMenu = (event: MouseEvent) => {
    if (this.roaming.view) event.preventDefault();
  };

  private readonly onWheel = (event: WheelEvent) => {
    if (this.roaming.view) {
      event.preventDefault();
      this.roaming.view.zoom(Math.exp(THREE.MathUtils.clamp(event.deltaY, -240, 240) * 0.0012));
      return;
    }
    const placing = this.placing;
    if (!placing) return;
    event.preventDefault();
    placing.wheel += event.deltaY;
    while (Math.abs(placing.wheel) >= WHEEL_NOTCH) {
      const step = Math.sign(placing.wheel);
      placing.wheel -= step * WHEEL_NOTCH;
      this.putPlacing(placing, { ...placing.place, turn: placing.place.turn - step * THING_TURN });
    }
  };

  // --- acts ------------------------------------------------------------------------------------------

  /** What there is to do something at in the room as drawn now. */
  private actTargets(): ActTargets {
    if (this.targets) return this.targets;
    const floor = this.floorBounds(this.layout);
    const plants = new Map<number, Point>();
    const blocks = new Map<number, Bounds>();
    const carried = this.roaming.carried();
    for (const given of this.things) {
      const thing = this.thingNow(given);
      if (!thing.place || carried.has(thing.id)) continue;
      const office = isOfficePlace(thing.place);
      if (!office && !this.loungeShown) continue;
      // Where the thing stands as drawn, or as the server has it, so a thing being moved counts where it was.
      const shown = this.drawnThings.get(thing.id)?.place ?? thing.place;
      const point = (place: RoomPlace) => (office ? { x: floor.minX + place.x, z: floor.minZ + place.z } : loungePoint(floor, place));
      if (canWater(thing.item)) plants.set(thing.id, point(shown));
      const footprint = this.thingFootprints.get(thing.item);
      if (!footprint || liesFlat(thing.item)) continue;
      const place = office ? shown : clampRoomPlace(shown, footprint);
      const reach = turnedFootprint(footprint, place.turn);
      const at = point(place);
      blocks.set(thing.id, { minX: at.x + reach.minX, maxX: at.x + reach.maxX, minZ: at.z + reach.minZ, maxZ: at.z + reach.maxZ });
    }
    this.targets = { windows: windowsOf(floor, this.loungeShown), plants, blocks, mat: this.bowls ? this.ground().mat : null };
    return this.targets;
  }

  /** The walk of an act for the room as it is now, built again when the room, the chair or the targets changed. */
  private actWalkFor(seat: Seated | undefined, act: SceneAct): Walk | null {
    if (!seat) return null;
    const targets = this.actTargets();
    if (act.plan !== this.plan || act.home !== seat.home || act.targets !== targets) {
      act.walk = actWalk(this.plan, seat.home, act.kind, act.interaction.target, targets, act.start, `act:${act.interaction.id}`);
      act.plan = this.plan;
      act.home = seat.home;
      act.targets = targets;
    }
    return act.walk;
  }

  private actOver(seat: Seated | undefined, act: SceneAct, now: number): boolean {
    const walk = this.actWalkFor(seat, act);
    return walk ? now >= walk.end : now >= act.start + ACT_KEEP;
  }

  /**
   * The act a person is doing at `now`, if any. One heard of only after it began is taken up only while
   * the figure is placed afresh (the room drawn, or shown again), so a figure never jumps.
   */
  private actNow(seat: Seated, now: number): { kind: ActKind; walk: Walk } | null {
    const list = this.acts.get(seat.person.id);
    if (!list) return null;
    for (const act of list) {
      if (act.skipped) continue;
      const walk = this.actWalkFor(seat, act);
      if (!walk || now < walk.start || now >= walk.end) continue;
      // While the user looks at this desk up close the figure sits, as it does instead of a walk: it
      // goes back to its chair and does not jump back out once the desk is let go.
      if (seat.person.id === this.focusId || this.roaming.holds(seat.person.id)) {
        act.skipped = true;
        continue;
      }
      if (!act.shown) {
        if (act.heard > walk.start + JOIN_GRACE && seat.follower.joined) {
          act.skipped = true;
          continue;
        }
        act.shown = true;
      }
      return { kind: lookOfAct(act.kind, act.interaction.target), walk };
    }
    return null;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.bubbles.dispose();
    cancelAnimationFrame(this.frame);
    this.stopArranging();
    this.stopPlacing();
    this.endSnowPress();
    this.onPick = null;
    this.onSnowman = null;
    const canvas = this.renderer.domElement;
    canvas.removeEventListener('pointerdown', this.onPointerDown);
    canvas.removeEventListener('pointermove', this.onPointerMove);
    canvas.removeEventListener('pointerup', this.onPointerUp);
    canvas.removeEventListener('pointercancel', this.onPointerCancel);
    canvas.removeEventListener('pointerleave', this.onPointerLeave);
    canvas.removeEventListener('wheel', this.onWheel);
    canvas.removeEventListener('contextmenu', this.onContextMenu);
    this.roamListener = null;
    this.roaming.dispose();
    this.seeThrough.clear();
    this.prompt.removeFromParent();
    this.resizeObserver.disconnect();
    this.intersectionObserver?.disconnect();
    document.removeEventListener('visibilitychange', this.onVisibility);
    this.controls.dispose();
    this.clearRoom();
    this.materials.dispose();
    this.geometries.dispose();
    this.blob.dispose();
    this.screens.dispose();
    this.renderer.dispose();
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
    this.labels.domElement.remove();
  }

  // --- building -------------------------------------------------------------------------------

  /** Dispose the geometries made for one object only (floors, rugs, shadows); shared ones stay. */
  private disposeOwnGeometries(group: THREE.Object3D): void {
    group.traverse(object => {
      const geometry = (object as THREE.Mesh).geometry as THREE.BufferGeometry | undefined;
      if (geometry && !this.geometries.has(geometry)) geometry.dispose();
    });
  }

  private clearRoom(): void {
    this.removeVisitor();
    // Built again at the next frame.
    for (const { figure } of this.cats.values()) figure.root.removeFromParent();
    this.cats.clear();
    this.bowlSet = null;
    this.clearGifts();
    this.snow?.dispose();
    this.snow = null;
    this.presents = null;
    this.sign = null;
    this.lively = [];
    this.roomMaterials = [];
    // Built again with the people (seatEveryone), on the materials made anew.
    this.endSnowPress();
    this.snowField?.group.removeFromParent();
    this.snowField?.dispose();
    this.snowField = null;
    for (const seat of this.seated.values()) {
      seat.labelObject.removeFromParent();
      seat.desk.dispose();
    }
    this.seated.clear();
    this.disposeOwnGeometries(this.people);
    this.disposeOwnGeometries(this.room);
    this.disposeOwnGeometries(this.lounge);
    this.people.clear();
    this.room.clear();
    this.lounge.clear();
    this.drawnThings.clear();
    if (this.placing) this.placing.materials.length = 0;
    this.lights.clear();
    this.sun?.shadow.map?.dispose();
    this.sun = null;
    this.clock = null;
    this.marker = null;
    this.walls = [];
    this.stage?.group.removeFromParent();
    this.stage?.shadow.geometry.dispose();
    this.stage = null;
    this.materials.dispose();
    this.screens.dispose();
    this.screens = buildScreens();
  }

  private buildLights(): void {
    const p = this.palette;
    const hemi = new THREE.HemisphereLight(p.hemiSky, p.hemiGround, p.hemiIntensity);
    this.lights.add(hemi);
    this.lights.add(new THREE.AmbientLight('#ffffff', p.ambient));
    const sun = new THREE.DirectionalLight(p.sun, p.sunIntensity);
    sun.castShadow = true;
    sun.shadow.mapSize.set(2048, 2048);
    sun.shadow.bias = -0.0004;
    sun.shadow.normalBias = 0.02;
    sun.shadow.radius = 4;
    this.lights.add(sun);
    this.lights.add(sun.target);
    this.sun = sun;
  }

  /** Bounds of the floor, walls included, for the people the layout has room for. */
  private floorBounds(layout: Layout, front = this.frontRoom) {
    const { minX, maxX, minZ, maxZ } = layout.bounds;
    return {
      minX: minX - MARGIN_SIDE,
      maxX: maxX + MARGIN_SIDE,
      minZ: minZ - MARGIN_BACK,
      maxZ: maxZ + MARGIN_FRONT + (front ? FRONT_ROOM : 0),
    };
  }

  private buildRoom(): void {
    this.dropPresents();
    for (const material of this.roomMaterials) this.materials.release(material);
    this.roomMaterials = this.materials.collect(() => this.raiseRoom());
    this.layPresents();
  }

  private raiseRoom(): void {
    const p = this.palette;
    const m = this.materials;
    const g = this.geometries;
    const room = this.room;
    this.snow?.dispose();
    this.snow = null;
    this.garden = null;
    this.sign = null;
    this.jukebox = null;
    this.lively = [];
    this.disposeOwnGeometries(room);
    room.clear();
    const festive = this.season === 'newyear';
    this.scene.background = new THREE.Color(festive && !p.night ? WINTER_SKY : p.background);
    const b = this.floorBounds(this.layout);
    const width = b.maxX - b.minX;
    const depth = b.maxZ - b.minZ;
    const cx = (b.minX + b.maxX) / 2;
    const cz = (b.minZ + b.maxZ) / 2;

    // The floor is a thick slab with soft edges, so the room reads as a small model on a table.
    const slab = new THREE.Mesh(g.roundBox(width + WALL_THICKNESS * 2, FLOOR_THICKNESS, depth + WALL_THICKNESS * 2, 0.12), m.matte(p.wallTrim));
    slab.position.set(cx, -FLOOR_THICKNESS / 2 - 0.001, cz);
    slab.receiveShadow = true;
    room.add(slab);
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(width, depth), m.matte(p.floor));
    floor.rotation.x = -Math.PI / 2;
    floor.position.set(cx, 0.001, cz);
    floor.receiveShadow = true;
    room.add(floor);
    room.add(buildBoards(b, p.boards, m));
    this.roomPickables = [];
    this.targets = null;
    this.roamRoom = null;
    const lounge = { minX: b.maxX, maxX: b.maxX + LOUNGE_WIDTH, minZ: b.minZ, maxZ: b.minZ + LOUNGE_DEPTH };
    if (this.loungeShown) {
      // The lounge: a soft carpet beside the desks' floor, on a slab of its own.
      const loungeSlab = new THREE.Mesh(g.roundBox(LOUNGE_WIDTH + WALL_THICKNESS, FLOOR_THICKNESS, LOUNGE_DEPTH + WALL_THICKNESS * 2, 0.12), m.matte(p.wallTrim));
      loungeSlab.position.set(lounge.minX + (LOUNGE_WIDTH + WALL_THICKNESS) / 2, -FLOOR_THICKNESS / 2 - 0.001, (lounge.minZ + lounge.maxZ) / 2);
      loungeSlab.receiveShadow = true;
      room.add(loungeSlab);
      const carpet = new THREE.Mesh(new THREE.PlaneGeometry(LOUNGE_WIDTH, LOUNGE_DEPTH), m.matte(p.carpet));
      carpet.rotation.x = -Math.PI / 2;
      carpet.position.set((lounge.minX + lounge.maxX) / 2, 0.001, (lounge.minZ + lounge.maxZ) / 2);
      carpet.receiveShadow = true;
      room.add(carpet);
    }

    // Four walls; the ones between the camera and the room are left out (`updateWalls`), so the room
    // is always seen cut open toward the viewer, whichever way it is turned. What hangs on a wall
    // goes with it: at New Year a garland along each, with wreaths at `wreaths`.
    const wall = m.matte(p.wall);
    const trim = m.matte(p.wallTrim);
    this.walls = [];
    const addWall = (out: THREE.Vector3, along: number, x: number, z: number, inner: number, wreaths: readonly Point[] = []): THREE.Group => {
      const group = new THREE.Group();
      const alongX = out.z !== 0;
      const body = new THREE.Mesh(
        alongX ? g.box(along, WALL_HEIGHT, WALL_THICKNESS) : g.box(WALL_THICKNESS, WALL_HEIGHT, along),
        wall,
      );
      body.position.set(x + out.x * WALL_THICKNESS / 2, WALL_HEIGHT / 2, z + out.z * WALL_THICKNESS / 2);
      body.receiveShadow = true;
      body.castShadow = true;
      group.add(body);
      const skirting = new THREE.Mesh(alongX ? g.box(inner, 0.14, 0.05) : g.box(0.05, 0.14, inner), trim);
      skirting.position.set(x - out.x * 0.025, 0.07, z - out.z * 0.025);
      group.add(skirting);
      const panelling = buildPanelling(inner, p, m, g);
      panelling.position.set(x, 0, z);
      panelling.rotation.y = Math.atan2(-out.x, -out.z);
      group.add(panelling);
      if (festive) {
        // Along the wall as it is seen from in the room.
        const { cos, sin } = { cos: Math.cos(panelling.rotation.y), sin: Math.sin(panelling.rotation.y) };
        const garland = buildGarland(inner - 0.1, wreaths.map(at => (at.x - x) * cos - (at.z - z) * sin), m, g);
        garland.object.position.set(x, 0, z);
        garland.object.rotation.y = panelling.rotation.y;
        group.add(garland.object);
        this.lively.push(garland);
      }
      room.add(group);
      this.walls.push({ group, out, at: new THREE.Vector3(x, 0, z) });
      return group;
    };
    const deskWindows = windowsOf(b, false);
    const windowCount = deskWindows.length;
    const spacing = (width - 2.6) / windowCount;
    /** Between two windows of the back wall: the clock, the sign that counts the days, then wreaths. */
    const gap = (i: number): Point => ({ x: b.minX + 1.9 + spacing * i, z: b.minZ });
    const shelfWidth = Math.min(2.2, depth * 0.35);
    const coolerZ = Math.min(b.maxZ - 0.6, b.minZ + 0.35 + shelfWidth + 2.1);
    const leftWreath = { x: b.minX, z: coolerZ + 1.1 };
    const backWall = addWall(new THREE.Vector3(0, 0, -1), width + WALL_THICKNESS * 2, cx, b.minZ, width,
      Array.from({ length: Math.max(0, windowCount - 3) }, (_, i) => gap(i + 3)));
    const leftWall = addWall(new THREE.Vector3(-1, 0, 0), depth, b.minX, cz, depth, leftWreath.z < b.maxZ - 0.9 ? [leftWreath] : []);
    const hangWindow = (group: THREE.Group, x: number, index: number) => {
      const win = buildWindow(1.4, 1.1, p, m, g, { snowy: festive, index });
      win.object.position.set(x, 1.45, b.minZ);
      group.add(win.object);
      this.roomPickables.push({ object: win.object, target: `window.${index}` });
      if (festive) this.lively.push(win);
    };
    if (this.loungeShown) {
      // Open into the lounge from the back wall as far as the lounge goes; the rest of the right wall
      // stands, and the lounge has walls of its own.
      const rest = b.maxZ - lounge.maxZ;
      if (rest > 0.05) addWall(new THREE.Vector3(1, 0, 0), rest, b.maxX, (lounge.maxZ + b.maxZ) / 2, rest);
      const loungeBack = addWall(new THREE.Vector3(0, 0, -1), LOUNGE_WIDTH + WALL_THICKNESS, lounge.minX + (LOUNGE_WIDTH + WALL_THICKNESS) / 2, lounge.minZ, LOUNGE_WIDTH,
        [-1, 1].map(side => ({ x: (lounge.minX + lounge.maxX) / 2 + side * 1.6, z: lounge.minZ })));
      addWall(new THREE.Vector3(1, 0, 0), LOUNGE_DEPTH, lounge.maxX, (lounge.minZ + lounge.maxZ) / 2, LOUNGE_DEPTH, [{ x: lounge.maxX, z: (lounge.minZ + lounge.maxZ) / 2 }]);
      addWall(new THREE.Vector3(0, 0, 1), LOUNGE_WIDTH + WALL_THICKNESS, lounge.minX + (LOUNGE_WIDTH + WALL_THICKNESS) / 2, lounge.maxZ, LOUNGE_WIDTH);
      const pane = windowsOf(b, true).find(w => w.lounge);
      if (pane) hangWindow(loungeBack, pane.x, windowCount);
    } else {
      addWall(new THREE.Vector3(1, 0, 0), depth, b.maxX, cz, depth, [{ x: b.maxX, z: cz }]);
    }
    addWall(new THREE.Vector3(0, 0, 1), width + WALL_THICKNESS * 2, cx, b.maxZ, width);

    // Windows along the back wall, a clock between two of them.
    deskWindows.forEach((pane, i) => hangWindow(backWall, pane.x, i));
    const clock = buildClock(p, m, g);
    // Between the first two windows, or before the only one.
    const clockX = windowCount > 1 ? gap(1).x : b.minX + 0.85;
    clock.group.position.set(clockX, 2.05, b.minZ + 0.03);
    clock.update();
    backWall.add(clock.group);
    this.roomPickables.push({ object: clock.group, target: 'clock' });
    this.clock = clock;
    if (festive) {
      const sign = buildSign(m, g);
      sign.object.position.set(windowCount > 2 ? gap(2).x : deskWindows[windowCount - 1].x + 1.28, 1.66, b.minZ);
      backWall.add(sign.object);
      this.lively.push(sign);
      this.sign = { sign, key: '' };
      this.writeSign();
    } else {
      const strings = buildStringLights(width - 0.5, p, m, g);
      strings.position.set(cx, WALL_HEIGHT - 0.12, b.minZ + 0.05);
      backWall.add(strings);
    }

    // The kitchen in the back corner on the left, its name and its cups on the wall over it.
    const kitchen = buildKitchen(p, m, g);
    const corner = kitchenOf(b);
    kitchen.object.position.set(corner.minX, 0, corner.minZ);
    room.add(kitchen.object);
    this.lively.push(kitchen);
    this.roomPickables.push({ object: kitchen.object, target: 'kitchen' });
    const overIt = buildKitchenWall(this.words.kitchen, m, g);
    overIt.position.copy(kitchen.object.position);
    backWall.add(overIt);
    room.add(this.place(buildKitchenMat(p, m, g), (corner.minX + KITCHEN.fridge + corner.maxX) / 2, corner.maxZ + 0.52));
    const under = buildBlob(this.blob, 1, 0.3, m);
    under.scale.set(KITCHEN.wide + 0.5, KITCHEN.deep + 0.5, 1);
    room.add(this.place(under, (corner.minX + corner.maxX) / 2, corner.minZ + KITCHEN.deep / 2));

    // The cats' bowls past the kitchen, there while the office server keeps them.
    const bowls = buildBowls(p.night, m, g);
    room.add(bowls.object);
    this.bowlSet = bowls;
    this.catGround = null;
    for (const id of BOWLS) this.roomPickables.push({ object: bowls.parts[id], target: bowlTarget(id) });

    // On the left wall: a tall bookshelf, a picture and a cooler.
    const shelf = buildBookshelf(shelfWidth, p, m, g);
    shelf.rotation.y = Math.PI / 2;
    shelf.position.set(b.minX, 0, b.minZ + 0.35 + shelfWidth / 2);
    room.add(shelf);
    this.roomPickables.push({ object: shelf, target: 'shelf' });
    const poster = buildPoster(3, m, g);
    poster.rotation.y = Math.PI / 2;
    poster.position.set(b.minX + 0.03, 1.65, b.minZ + 0.35 + shelfWidth + 1.0);
    if (poster.position.z < b.maxZ - 0.8) {
      leftWall.add(poster);
      this.roomPickables.push({ object: poster, target: 'poster' });
    }
    const cooler = buildCooler(m, g);
    cooler.position.set(b.minX + 0.4, 0, coolerZ);
    if (cooler.position.z > b.minZ + shelfWidth + 1) {
      room.add(cooler);
      this.roomPickables.push({ object: cooler, target: 'cooler' });
    }
    room.add(this.place(buildBlob(this.blob, 0.9, 0.35, m), b.minX + 0.4, cooler.position.z));

    // The music box between the bookshelf and the cooler, under the picture.
    if (this.music !== null) {
      const jukebox = buildJukebox(m, g);
      const spot = jukeboxSpot(b);
      jukebox.object.position.set(spot.x, 0, spot.z);
      jukebox.object.rotation.y = Math.PI / 2;
      room.add(jukebox.object);
      this.roomPickables.push({ object: jukebox.object, target: 'jukebox' });
      room.add(this.place(buildBlob(this.blob, 1.1, 0.35, m), spot.x + 0.05, spot.z));
      this.jukebox = jukebox;
    }

    // Big plants in two corners.
    const back = buildPlant(11, 3.2, m, g);
    back.position.set(b.maxX - 0.55, 0, b.minZ + 0.55);
    room.add(back);
    this.roomPickables.push({ object: back, target: 'plant.back' });
    room.add(this.place(buildBlob(this.blob, 1.1, 0.4, m), b.maxX - 0.55, b.minZ + 0.55));
    const front = buildPlant(23, 2.6, m, g);
    front.position.set(b.minX + 0.5, 0, b.maxZ - 0.5);
    room.add(front);
    this.roomPickables.push({ object: front, target: 'plant.front' });
    room.add(this.place(buildBlob(this.blob, 0.9, 0.4, m), b.minX + 0.5, b.maxZ - 0.5));

    // A rug and a frame under every desk, and a lamp over it.
    for (const desk of this.layout.desks) {
      const deskWidth = desk.maxX - desk.minX;
      const edge = buildRug(deskWidth + 1.6, SIDE_DEPTH * 2 + 2.4, p.rugEdge, m);
      const rug = buildRug(deskWidth + 1.36, SIDE_DEPTH * 2 + 2.16, p.rug, m);
      rug.position.y += 0.001;
      for (const piece of [edge, rug]) {
        piece.position.x = (desk.minX + desk.maxX) / 2;
        piece.position.z = desk.z;
        room.add(piece);
      }
      // Over the seams between the seats, where they hang over nobody's head or screen.
      const lamps = Math.max(1, Math.round(deskWidth / 2.6));
      for (let i = 0; i < lamps; i += 1) {
        const lamp = buildPendant(WALL_HEIGHT, p, m, g);
        lamp.position.set(desk.minX + ((i + 0.5) / lamps) * deskWidth, 0, desk.z);
        room.add(lamp);
      }
      const frame = buildDeskFrame(desk.pairs, p, m, g);
      frame.position.set((desk.minX + desk.maxX) / 2, 0, desk.z);
      room.add(frame);
      const shadow = buildBlob(this.blob, 1, 0.28, m);
      shadow.scale.set(deskWidth + 0.6, SIDE_DEPTH * 2 + 0.6, 1);
      shadow.position.set((desk.minX + desk.maxX) / 2, 0.006, desk.z);
      room.add(shadow);
    }

    // In the evening a warm light hangs over every desk, and one over the lounge.
    if (p.night) {
      for (const desk of this.layout.desks) {
        const glow = new THREE.PointLight('#ffc98a', 9, 7, 1.6);
        glow.position.set((desk.minX + desk.maxX) / 2, 2.3, desk.z);
        room.add(glow);
      }
      if (this.loungeShown) {
        const glow = new THREE.PointLight('#ffc98a', 9, 8, 1.6);
        glow.position.set((lounge.minX + lounge.maxX) / 2, 2.3, (lounge.minZ + lounge.maxZ) / 2);
        room.add(glow);
      }
    }

    // At New Year a tree in the front corner on the right (kept free of things, officeFloor.ts) with a
    // present for everyone, a snowy garden round the building, and snow that falls there.
    if (festive) {
      const at = { x: b.maxX - TREE_OFF, z: b.maxZ - TREE_OFF };
      const tree = buildTree(m, g);
      tree.object.position.set(at.x, 0, at.z);
      room.add(tree.object);
      this.lively.push(tree);
      this.roomPickables.push({ object: tree.object, target: 'tree' });
      room.add(this.place(buildBlob(this.blob, 1.2, 0.35, m), at.x, at.z));
      const glow = new THREE.PointLight('#ffcf8f', p.night ? 3.4 : 2.1, 3.4, 1.4);
      glow.position.set(at.x - 0.55, 1, at.z - 0.55);
      room.add(glow);
      const floors = this.loungeShown ? [b, lounge] : [b];
      this.garden = gardenOf(floors);
      room.add(buildGarden(this.garden, m, g));
      const snow = buildSnow(floors, WALL_HEIGHT + 1.4);
      room.add(snow.object);
      this.snow = snow;
    }

    this.updateWalls();
    this.pickables = [...this.roomPickables, ...this.pickables.filter(pickable => pickable.thing !== undefined)];

    // The sun's shadow box covers the floor, the lounge's too.
    if (this.sun) {
      const sun = this.sun;
      const shown = this.shownBounds();
      const sx = (shown.minX + shown.maxX) / 2;
      const reach = Math.max(shown.maxX - shown.minX, depth) * 0.75 + 2;
      sun.position.set(sx + 6, 12, cz + 9);
      sun.target.position.set(sx, 0, cz);
      sun.shadow.camera.left = -reach;
      sun.shadow.camera.right = reach;
      sun.shadow.camera.top = reach;
      sun.shadow.camera.bottom = -reach;
      sun.shadow.camera.near = 1;
      sun.shadow.camera.far = 40;
      sun.shadow.camera.updateProjectionMatrix();
      sun.shadow.map?.dispose();
      sun.shadow.map = null;
    }
  }

  /** Under the New Year tree a present for everyone in the room, in the colour of their shirt; wrapped again when that changes. */
  private layPresents(): void {
    const colors = this.season === 'newyear'
      ? [...this.seated.values()].map(({ person }) => person).sort((a, b) => (a.id < b.id ? -1 : 1)).map(person => lookOf(person.id, person.look).shirt)
      : [];
    const key = colors.join(',');
    if (this.presents?.key === key) return;
    this.dropPresents();
    if (colors.length === 0) return;
    let group = new THREE.Group();
    const materials = this.materials.collect(() => { group = buildPresents(colors, this.materials, this.geometries); });
    const floor = this.floorBounds(this.layout);
    group.position.set(floor.maxX - TREE_OFF, 0, floor.maxZ - TREE_OFF);
    this.room.add(group);
    this.presents = { group, materials, key };
  }

  private dropPresents(): void {
    if (!this.presents) return;
    this.presents.group.removeFromParent();
    this.releaseParts(this.presents.group, this.presents.materials);
    this.presents = null;
  }

  /** The days to the new year on the sign, by this computer's calendar; written again when they change. */
  private writeSign(): void {
    if (!this.sign) return;
    const left = countdownAt(new Date());
    const key = JSON.stringify(left);
    if (key === this.sign.key) return;
    this.sign.key = key;
    this.sign.sign.write(this.words.countdown(left));
  }

  private place<T extends THREE.Object3D>(object: T, x: number, z: number): T {
    object.position.x = x;
    object.position.z = z;
    return object;
  }

  private seatEveryone(people: OfficePerson[], seats: readonly number[], label: (person: OfficePerson) => PersonLabel): void {
    // Whoever had no `since` keeps the moment this computer saw them become idle.
    const idleSeen = new Map([...this.seated].map(([id, seat]) => [id, seat.idleSeen]));
    for (const seat of this.seated.values()) {
      seat.labelObject.removeFromParent();
      seat.desk.dispose();
      seat.character.dispose();
    }
    this.seated.clear();
    this.disposeOwnGeometries(this.people);
    this.people.clear();
    // Room for the highest seat taken: a seat left empty by someone who went stays empty.
    const layout = layoutFor(seats.length > 0 ? Math.max(...seats) + 1 : 0);
    const roomChanged = JSON.stringify(layout.bounds) !== JSON.stringify(this.layout.bounds)
      || layout.desks.length !== this.layout.desks.length
      || layout.desks.some((d, i) => d.pairs !== this.layout.desks[i]?.pairs);
    this.layout = layout;
    if (roomChanged) {
      this.buildRoom();
      this.fitted = false;
    }
    const plan = floorPlan(layout, this.floorBounds(layout), this.music !== null);
    this.plan = plan;
    // The office's things among the desks stand anew in a room of another size, and the lounge beside it.
    if (roomChanged) this.drawThings();
    else this.refreshSnow();
    this.roamRoom = null;
    const m = this.materials;
    const g = this.geometries;
    const p = this.palette;

    // Empty places, at the end of a desk or left by someone who went, get a bare top.
    const taken = new Set(seats);
    for (const desk of layout.desks) {
      for (let place = 0; place < desk.pairs * 2; place += 1) {
        if (taken.has(desk.desk * PAIRS_PER_DESK * 2 + place)) continue;
        const pair = Math.floor(place / 2);
        const side = place % 2 === 0 ? 1 : -1;
        const top = buildDeskTop(p.deskEmpty, m, g);
        const holder = new THREE.Group();
        holder.position.set(desk.minX + (pair + 0.5) * SEAT_WIDTH, 0, desk.z + side * SIDE_DEPTH / 2);
        holder.add(top);
        this.people.add(holder);
      }
    }

    const now = this.now();
    people.forEach((person, index) => {
      const seat = layout.seats[seats[index]];
      const look = this.figureOf(person);
      const seed = hashId(person.id);
      // The seat's own frame: the person at +z looking toward -z, the desk top at the origin.
      const group = new THREE.Group();
      group.position.set(seat.x, 0, seat.deskZ + seat.side * SIDE_DEPTH / 2);
      group.rotation.y = seat.side === 1 ? 0 : Math.PI;
      this.people.add(group);

      group.add(buildDeskTop(look.desk, m, g));
      const desk = this.buildDeskOf(look, person, seed);
      group.add(desk.group);

      // Chair and person face the desk.
      const sitter = new THREE.Group();
      sitter.position.z = SITTER_Z;
      sitter.rotation.y = Math.PI;
      group.add(sitter);
      const chair = buildChair(look.chair, m, g);
      sitter.add(chair);
      sitter.add(this.place(buildBlob(this.blob, 0.9, 0.3, m), 0, 0));
      const character = buildCharacter(look, m, g, seed);
      sitter.add(character.root);

      const element = document.createElement('div');
      element.className = 'office-name';
      const dot = document.createElement('span');
      dot.className = 'office-name-dot';
      dot.setAttribute('aria-hidden', 'true');
      const name = document.createElement('span');
      name.className = 'office-name-text';
      const note = document.createElement('span');
      note.className = 'office-name-note';
      note.hidden = true;
      element.append(dot, name, note);
      const labelObject = new CSS2DObject(element);
      labelObject.center.set(0.5, 1);
      character.labelAnchor.add(labelObject);
      this.bubbles.anchor(person.id, character.labelAnchor);
      const chairAnchor = new THREE.Object3D();
      chairAnchor.position.set(0, SEAT_HEIGHT + 0.9, 0);
      sitter.add(chairAnchor);

      // The chair on the floor: the group turned for side -1 turns the sitter's offset with it.
      const home = homeOf(seat, group.position.z + seat.side * sitter.position.z, plan);
      const seated: Seated = {
        person, group, character, look, seed, desk, deskKey: deskKey(person.desk, person.arrangement), lookKey: this.figureKey(person),
        label: element, labelName: name, labelNote: note, labelObject, chairAnchor,
        home, follower: createFollower(home), idleSeen: idleSeen.get(person.id) ?? now,
      };
      this.seated.set(person.id, seated);
      this.applyPerson(seated, person, label(person));
      // Start in the pose of the state, not easing into it.
      character.update(0, 10);

      if (person.you) {
        this.marker = buildYouMarker(m, g);
        sitter.add(this.marker);
      }
    });
    this.bubbles.retain([...people.map(person => person.id), ...(this.visitor ? [VISITOR_ID] : []), ...this.cats.keys()]);
    // Chairs came or went: they are in the way of a walk.
    this.roamRoom = null;
    this.fit();
    if (this.focusId) this.aimAt(this.focusId, false);
  }

  private buildDeskOf(look: Look, person: OfficePerson, seed: number): Desk {
    return buildDesk(look, person.desk, seed, {
      palette: this.palette,
      materials: this.materials,
      geometries: this.geometries,
      screens: this.screens,
    }, person.arrangement);
  }

  /** What a person's figure wears: what they chose and bought, and the season's hat over it unless they took it off. */
  private figureOf(person: OfficePerson): Look {
    const look = lookOf(person.id, person.look);
    return dressed(look, look.seasonHat ? this.seasonWear(person.wear) : person.wear);
  }

  /** The same string for the same figure: the choice, the clothes and the season. */
  private figureKey(person: OfficePerson): string {
    return `${lookKey(person.look)}|${wearKey(person.wear)}|${this.season ?? ''}`;
  }

  /** The clothes with the season's own: at New Year a Santa hat on everyone but who wears a New Year hat already. */
  private seasonWear(wear: Wear | undefined): Wear | undefined {
    return this.season === 'newyear' ? newYearWear(wear) : wear;
  }

  /**
   * Builds the person's figure again when what it wears changed. The figure only: the desk, chair and
   * mug keep the colours of the person's id.
   */
  private redress(seat: Seated, person: OfficePerson): void {
    const figure = this.figureKey(person);
    if (figure === seat.lookKey) return;
    seat.look = this.figureOf(person);
    const character = buildCharacter(seat.look, this.materials, this.geometries, seat.seed);
    const sitter = seat.character.root.parent;
    seat.character.root.removeFromParent();
    seat.character.dispose();
    sitter?.add(character.root);
    character.setState(poseOf(person));
    // Where the old figure was: out in the room if it was walking.
    placeFigure(seat.follower.pose, seat.home, character);
    character.update(0, 10);
    seat.character = character;
    seat.lookKey = figure;
    this.anchorLabel(seat);
  }

  private applyPerson(seat: Seated, person: OfficePerson, label: PersonLabel): void {
    if (person.state === 'idle' && seat.person.state !== 'idle') seat.idleSeen = this.now();
    seat.person = person;
    this.redress(seat, person);
    const key = deskKey(person.desk, person.arrangement);
    if (key !== seat.deskKey) {
      seat.desk.group.removeFromParent();
      seat.desk.dispose();
      seat.desk = this.buildDeskOf(seat.look, person, seat.seed);
      seat.group.add(seat.desk.group);
      seat.deskKey = key;
    }
    seat.character.setState(poseOf(person));
    seat.desk.setState(poseOf(person));
    this.anchorLabel(seat);
    seat.labelName.textContent = label.name;
    seat.labelNote.textContent = label.note ?? '';
    seat.labelNote.hidden = !label.note;
    seat.label.title = label.title;
    seat.label.dataset.state = shownState(person) satisfies ShownState;
    seat.label.classList.toggle('office-name-you', person.you === true);
    this.showNames();
  }

  /**
   * The figure sits at its desk with the label and speech bubbles over its head, or while the person
   * is away from their computer it is gone, and they hang over the empty chair.
   */
  private anchorLabel(seat: Seated): void {
    const gone = awayFromDesk(seat.person) && !this.roaming.holds(seat.person.id);
    const anchor = gone ? seat.chairAnchor : seat.character.labelAnchor;
    if (seat.labelObject.parent !== anchor) anchor.add(seat.labelObject);
    this.bubbles.anchor(seat.person.id, anchor);
    seat.character.root.visible = !gone;
  }

  // --- camera and drawing -------------------------------------------------------------------

  private resize(): void {
    const width = Math.max(1, this.container.clientWidth);
    const height = Math.max(1, this.container.clientHeight);
    this.renderer.setSize(width, height, false);
    this.renderer.domElement.style.width = `${width}px`;
    this.renderer.domElement.style.height = `${height}px`;
    this.labels.setSize(width, height);
    this.fit();
    // A desk being arranged keeps filling the view.
    const arranged = this.arranging && this.seated.get(this.arranging.id);
    if (arranged) this.aimArranging(arranged, false);
    this.schedule(true);
  }

  /**
   * Frame the whole room as it is turned now: its floor and walls fill the view with a little air
   * around them. The view is centred on the camera's axis, so a turn goes around the view's middle.
   */
  private fit(): void {
    const width = Math.max(1, this.container.clientWidth);
    const height = Math.max(1, this.container.clientHeight);
    const room = this.roomFrame(this.azimuth, this.elevation);
    const aspect = width / height;
    let viewWidth = room.width;
    let viewHeight = room.width / aspect;
    if (viewHeight < room.height) {
      viewHeight = room.height;
      viewWidth = room.height * aspect;
    }
    this.camera.left = -viewWidth / 2;
    this.camera.right = viewWidth / 2;
    this.camera.top = viewHeight / 2;
    this.camera.bottom = -viewHeight / 2;
    this.camera.near = 1;
    this.camera.far = CAMERA_DISTANCE * 2;
    if (!this.fitted) {
      this.camera.zoom = 1;
      this.controls.target.copy(room.target);
      this.fitted = true;
    }
    // Zoom counts from the whole room, which has just changed: as close as before, in metres.
    if (!this.arranging && !this.placing) this.controls.maxZoom = this.closest();
    this.placeCamera();
  }

  /** How close the user may zoom; arranging a desk comes closer for a while. */
  private closest(): number {
    return closestZoom(this.camera.right - this.camera.left, this.camera.top - this.camera.bottom);
  }

  /** How close the camera comes to a desk it is asked to look at. */
  private deskZoom(): number {
    return focusZoom(this.camera.right - this.camera.left, this.camera.top - this.camera.bottom);
  }

  /**
   * Where the camera looks, and how wide and high the view must be at least, to show the whole room,
   * floor and walls, with a little air around it, seen from these angles.
   */
  private roomFrame(azimuth: number, elevation: number): { target: THREE.Vector3; width: number; height: number } {
    return this.frameOf(this.seenBounds(), azimuth, elevation);
  }

  /** What the whole view shows: the floors, and at New Year some of the garden round them. */
  private seenBounds(): Bounds {
    const b = this.shownBounds();
    const more = this.season === 'newyear' ? GARDEN_SEEN : 0;
    return { minX: b.minX - more, maxX: b.maxX + more, minZ: b.minZ - more, maxZ: b.maxZ + more };
  }

  /** Where the camera looks, and how wide and high the view must be, to show this floor and its walls. */
  private frameOf(b: Bounds, azimuth: number, elevation: number): { target: THREE.Vector3; width: number; height: number } {
    const center = new THREE.Vector3((b.minX + b.maxX) / 2, 0.6, (b.minZ + b.maxZ) / 2);
    const { right, up } = viewBasis(viewDirection(azimuth, elevation));
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const corner = new THREE.Vector3();
    for (const x of [b.minX - WALL_THICKNESS, b.maxX + WALL_THICKNESS]) {
      for (const y of [-FLOOR_THICKNESS, WALL_HEIGHT]) {
        for (const z of [b.minZ - WALL_THICKNESS, b.maxZ + WALL_THICKNESS]) {
          corner.set(x, y, z).sub(center);
          minX = Math.min(minX, corner.dot(right));
          maxX = Math.max(maxX, corner.dot(right));
          minY = Math.min(minY, corner.dot(up));
          maxY = Math.max(maxY, corner.dot(up));
        }
      }
    }
    const pad = 1.08;
    return {
      target: center.addScaledVector(right, (minX + maxX) / 2).addScaledVector(up, (minY + maxY) / 2),
      width: (maxX - minX) * pad,
      height: (maxY - minY) * pad,
    };
  }

  /** Ask for a frame; `now` draws one even in still mode (the camera moved). */
  private schedule(now = false): void {
    if (this.disposed) return;
    if (now) this.dirty = true;
    cancelAnimationFrame(this.frame);
    if (!this.visible || !this.onScreen) return;
    this.frame = requestAnimationFrame(time => this.tick(time));
  }

  /**
   * Since when, on the server's clock, the person may get up for a walk: nothing keeps them in their
   * chair (or out of it) and nobody is looking at their desk. Null while they may not.
   */
  private idleSince(seat: Seated): number | null {
    const person = seat.person;
    // A gift on the desk keeps them in their chair until the robot has taken the empties.
    if (staysSeated(person) || person.id === this.focusId || this.giftSeats.has(person.id)) return null;
    return this.idleSinceOf(seat);
  }

  /** Since when the person is idle, on the server's clock, whoever looks at their desk. */
  private idleSinceOf(seat: Seated): number {
    const since = seat.person.since;
    return since !== undefined && Number.isFinite(since) ? since / 1000 : seat.idleSeen;
  }

  private tick(time: number): void {
    if (this.disposed || !this.visible || !this.onScreen) return;
    const animate = !this.still;
    if (animate && time - this.lastDraw < (this.roaming.lively ? ROAM_FRAME_MS : FRAME_MS) - 2) {
      this.frame = requestAnimationFrame(next => this.tick(next));
      return;
    }
    this.lastDraw = time;
    this.timer.update(time);
    // The first frame's time can come from before the timer started: never a step back.
    const delta = animate ? Math.max(0, Math.min(this.timer.getDelta(), 0.1)) : 10;
    // Everything that moves goes by the server's clock, so every computer shows the same moment.
    const now = this.now();
    const elapsed = animate ? now : 0;
    // Back from a hidden page: every figure is placed where it is now, walking or not.
    const rejoin = Math.abs(now - this.lastNow) > REJOIN_SECONDS;
    this.lastNow = now;
    if (this.turnGoal) this.stepTurn(animate ? 1 - Math.exp(-delta * 5) : 1);
    if (this.focusGoal) this.stepFocus(animate ? 1 - Math.exp(-delta * 5) : 1);
    // A ball being rolled grows frame by frame, still or not.
    const rolling = this.rolling !== null;
    if (rolling) {
      this.growBall();
      this.dirty = true;
    }
    if (animate || this.dirty) {
      if (animate) this.stepRoaming(now, delta);
      this.moveGifts(now, elapsed);
      for (const seat of this.seated.values()) {
        // Doing something they asked for; else around and nobody looking at their desk: free to get
        // up. Still, everyone sits.
        let act: { kind: ActKind; walk: Walk } | null = null;
        let play: Walk | null = null;
        const { motion } = seat.character;
        const roams = animate && this.roaming.place(this.roamFigure(seat), now, delta);
        if (roams) {
          // Walking about, or back from it: Roaming.ts placed the figure.
          this.actNow(seat, now);
        } else if (animate) {
          if (rejoin) seat.follower.joined = false;
          play = this.playNow(seat, now);
          act = play ? null : this.actNow(seat, now);
          if (play) followAct(seat.follower, seat.home, play, now, delta);
          else if (act) followAct(seat.follower, seat.home, act.walk, now, delta);
          else follow(seat.follower, seat.home, this.plan, seat.seed, now, this.idleSince(seat), delta);
        } else {
          settle(seat.follower, seat.home);
        }
        placeFigure(seat.follower.pose, seat.home, seat.character);
        if (!roams) {
          motion.act = play ? 'play' : act ? act.kind : null;
          // At the table from the first step up to it to the last: eased in and out over a second.
          motion.actPhase = play ? playPhase(play, now) : act ? actPhase(act.walk, now) : -1;
          motion.gesture = null;
          motion.lift = 0;
          motion.tip = 0;
        }
        motion.treat = this.treats.get(seat.person.id) ?? null;
        seat.character.update(elapsed, delta);
        seat.desk.update(elapsed);
      }
      for (const drawn of this.drawnThings.values()) drawn.part.update?.(elapsed);
      this.placing?.part.update?.(elapsed);
      // The snow, the steam and the lights by the server's clock; still, they stand as they are now.
      this.snow?.update(now, this.roaming.camera ?? this.camera);
      for (const thing of this.lively) thing.update(now);
      this.snowField?.update();
      this.writeSign();
      this.moveVisitor(now, animate, elapsed, delta);
      this.showBowls(now);
      this.moveCats(now, animate, delta);
      this.clock?.update();
      this.jukebox?.update(elapsed, playingAt(this.music ?? [], now * 1000) !== null);
      if (this.marker) {
        // The ring goes with the user's figure as it walks about.
        const me = this.roaming.view ? this.me() : null;
        const under = me?.character.root.position;
        this.marker.position.set(under?.x ?? 0, 0, under?.z ?? 0);
        const ring = this.marker.children[0] as THREE.Mesh;
        const pulse = animate ? (Math.sin(elapsed * 2.4) + 1) / 2 : 0.5;
        (ring.material as THREE.MeshBasicMaterial).opacity = 0.45 + pulse * 0.4;
        ring.scale.setScalar(1 + pulse * 0.06);
      }
      const camera = this.roaming.camera ?? this.camera;
      this.lookPast(camera, delta);
      this.seeThrough.draw(() => this.renderer.render(this.scene, camera));
      this.labels.render(this.scene, camera);
      this.dirty = false;
      this.onDrawn?.();
      this.onDrawn = null;
    }
    if (animate || rolling) {
      // A camera glide above asks for a frame of its own (the controls' change event); drop it, or
      // every glide would leave one more loop running.
      cancelAnimationFrame(this.frame);
      this.frame = requestAnimationFrame(next => this.tick(next));
    }
  }
}

/** How high an object reaches, from what is drawn of it. */
function heightOf(object: THREE.Object3D): number {
  object.updateWorldMatrix(true, true);
  const box = new THREE.Box3().setFromObject(object);
  return Number.isFinite(box.max.y) ? box.max.y : 0;
}

/** How far into playing a figure at the table is, for its arms: half once it stands there, -1 on its way. */
function playPhase(walk: Walk, now: number): number {
  const stay = walk.recalled ? undefined : walk.segments.find(segment => segment.kind === 'stay');
  return stay && now >= stay.t0 ? Math.min(0.5, (now - stay.t0) * 0.5) : -1;
}

/** Whether the visitor stops to say a word to someone: they are at their desk, awake and in no meeting. */
function listensToVisitor(person: OfficePerson): boolean {
  const shown = shownState(person);
  return shown === 'working' || shown === 'active' || shown === 'idle';
}

/** Whether an object is drawn: it and everything it hangs from are visible. */
function drawnInScene(object: THREE.Object3D): boolean {
  for (let node: THREE.Object3D | null = object; node; node = node.parent) if (!node.visible) return false;
  return true;
}

/** Whether `object` is `ancestor` or hangs from it. */
function isWithin(object: THREE.Object3D, ancestor: THREE.Object3D): boolean {
  for (let node: THREE.Object3D | null = object; node; node = node.parent) if (node === ancestor) return true;
  return false;
}

/** A softly pulsing ring on the floor around the user's own chair. */
function buildYouMarker(materials: Materials, geometries: Geometries): THREE.Group {
  const group = new THREE.Group();
  const ring = new THREE.Mesh(
    geometries.get('youRing', () => new THREE.RingGeometry(0.52, 0.62, 40)),
    materials.own(new THREE.MeshBasicMaterial({ color: '#ffcf4d', transparent: true, opacity: 0.7, depthWrite: false })),
  );
  ring.rotation.x = -Math.PI / 2;
  ring.position.y = 0.012;
  group.add(ring);
  return group;
}
