import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { CSS2DObject, CSS2DRenderer } from 'three/examples/jsm/renderers/CSS2DRenderer.js';
import type { OfficePerson, OfficeState } from '../officeTypes';
import { Bubbles } from './bubbles';
import { DeskArranger, type ArrangeHandle, type ArrangeListener } from './arrange';
import { buildCharacter, type Character } from './character';
import { buildDesk, deskKey, type Desk } from './desk';
import { layoutFor, PAIRS_PER_DESK, seatNumbers, SEAT_WIDTH, SIDE_DEPTH, type Layout } from './layout';
import { hashId, lookKey, lookOf, type Look } from './look';
import { blobTexture, DAY, Geometries, Materials, NIGHT, type RoomPalette } from './materials';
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
import { nearestAngle, VIEW_AZIMUTH, VIEW_ELEVATION, viewBasis, viewDirection, wallFacesViewer } from './view';
import { createFollower, floorPlan, follow, homeOf, placeFigure, settle, type FloorPlan, type Follower, type Home } from './wander';

/**
 * The office room: a small diorama seen from above at an angle, one desk seat per person, drawn
 * with Three.js. The page owns the data; this class only draws it. It draws at most 30 frames a
 * second, none while the page is hidden or off screen, and a single still frame in `still` mode.
 * Everyone sits at the seat the office server gave them, and every figure moves by the server's
 * clock ({@link OfficeScene.setClock}), so every computer shows the same room at the same moment.
 */

export interface SceneOptions {
  night: boolean;
  /** Draw still frames only: reduced motion or low-resource mode. */
  still: boolean;
}

export interface PersonLabel {
  name: string;
  /** Read out and shown on hover: the state in words. */
  title: string;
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
  labelObject: CSS2DObject;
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
const WALL_THICKNESS = 0.22;
const MARGIN_SIDE = 1.6;
const MARGIN_BACK = 1.7;
const MARGIN_FRONT = 1.1;
const FLOOR_THICKNESS = 0.32;
const FRAME_MS = 1000 / 30;
/** A frame this long after the last one (the page was hidden) places every figure afresh. */
const REJOIN_SECONDS = 1;
/** One press of a turn button turns the view this far around the room. */
const TURN_STEP = Math.PI / 4;
/** While arranging, the desk is seen from its owner's side, from this high above it. */
const ARRANGE_ELEVATION = THREE.MathUtils.degToRad(52);
const CAMERA_DISTANCE = 60;
/** How close the camera comes to a desk it is asked to look at. */
const FOCUS_ZOOM = 2.6;
/** How close the user may zoom; arranging a desk comes closer for a while. */
const MAX_ZOOM = 3.5;
/** While arranging, the desk top and what stands on it (this high) fill this share of the view. */
const ARRANGE_FILL = 0.8;
const ARRANGE_HEIGHT = 0.55;
/**
 * And stand this share of the view's height above its middle, so more of the room's foot stays clear
 * for what is laid over it there.
 */
const ARRANGE_RAISE = 0.04;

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
  private walls: { group: THREE.Group; out: THREE.Vector3 }[] = [];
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
    this.bubbles = new Bubbles(() => this.schedule(true), this.still);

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
    this.controls.maxZoom = MAX_ZOOM;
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
    this.scene.add(this.people);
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
    } else {
      for (const person of sorted) {
        const seat = this.seated.get(person.id);
        if (!seat) continue;
        this.applyPerson(seat, person, label(person));
      }
    }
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
    if (palette !== this.palette) {
      this.palette = palette;
      // Every colour of the room changes, so build it again with the people in it.
      const kept = [...this.seated.keys()].flatMap(id => {
        const seat = this.seated.get(id);
        return seat ? [{ person: seat.person, name: seat.labelName.textContent ?? seat.person.name, title: seat.label.title }] : [];
      });
      this.clearRoom();
      this.buildLights();
      this.buildRoom();
      this.order = [];
      const labels = new Map(kept.map(entry => [entry.person.id, { name: entry.name, title: entry.title }]));
      this.setPeople(kept.map(entry => entry.person), person => labels.get(person.id) ?? { name: person.name, title: '' });
    }
    if (stillChanged) this.dirty = true;
    this.schedule();
  }

  /** Put the camera back where it starts, turned as at first; while arranging, back in front of the desk. */
  resetView(): void {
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
    const from = this.turnGoal ?? { azimuth: this.azimuth, elevation: this.elevation };
    const azimuth = from.azimuth - direction * TURN_STEP;
    const glide = !this.still;
    this.turnTo(azimuth, from.elevation, glide);
    const arranging = this.arranging && this.seated.get(this.arranging.id);
    if (arranging) {
      this.aimArranging(arranging, glide);
    } else if (this.focusId === null) {
      // The whole room in view, framed again for where it is turned: a long room turned across fits.
      const room = this.roomFrame(azimuth, from.elevation);
      const zoom = Math.min(
        (this.camera.right - this.camera.left) / room.width,
        (this.camera.top - this.camera.bottom) / room.height,
      );
      this.focusGoal = { target: room.target, zoom: THREE.MathUtils.clamp(zoom, this.controls.minZoom, MAX_ZOOM) };
      if (!glide) this.stepFocus(1);
    }
  }

  /** Bring the camera close to one person's desk, or back to the whole room with null. */
  focus(id: string | null): void {
    if (this.disposed || id === this.focusId) return;
    this.focusId = id;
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
    this.controls.maxZoom = MAX_ZOOM;
    this.fit();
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
    else this.controls.maxZoom = MAX_ZOOM;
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
    const zoom = Math.max(FOCUS_ZOOM, share * ARRANGE_FILL);
    const raise = ((this.camera.top - this.camera.bottom) / zoom) * ARRANGE_RAISE;
    const target = middle
      .addScaledVector(right, (minX + maxX) / 2)
      .addScaledVector(up, (minY + maxY) / 2 - raise);
    this.controls.maxZoom = Math.max(MAX_ZOOM, zoom);
    this.focusGoal = { target, zoom };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  private aimAt(id: string, glide: boolean): void {
    const seat = this.seated.get(id);
    if (!seat) return;
    const target = new THREE.Vector3(0, DESK_HEIGHT, 0.1);
    seat.group.localToWorld(target);
    this.focusGoal = { target, zoom: FOCUS_ZOOM };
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
    if (!this.arranging) this.controls.maxZoom = Math.max(MAX_ZOOM, Math.min(this.controls.maxZoom, this.camera.zoom));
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
    const view = this.viewDir();
    for (const wall of this.walls) wall.group.visible = !wallFacesViewer(wall.out, view);
  }

  /**
   * While a desk is arranged only it is drawn: no room, no other seat, no chair or figure, and a soft
   * shadow under it. Null draws everything again.
   */
  private isolate(seat: Seated | null): void {
    this.room.visible = !seat;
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

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.bubbles.dispose();
    cancelAnimationFrame(this.frame);
    this.stopArranging();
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
    for (const seat of this.seated.values()) {
      seat.labelObject.removeFromParent();
      seat.desk.dispose();
    }
    this.seated.clear();
    this.disposeOwnGeometries(this.people);
    this.disposeOwnGeometries(this.room);
    this.people.clear();
    this.room.clear();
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
    this.scene.background = new THREE.Color(p.background);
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
  private floorBounds(layout: Layout) {
    const { minX, maxX, minZ, maxZ } = layout.bounds;
    return {
      minX: minX - MARGIN_SIDE,
      maxX: maxX + MARGIN_SIDE,
      minZ: minZ - MARGIN_BACK,
      maxZ: maxZ + MARGIN_FRONT,
    };
  }

  private buildRoom(): void {
    const p = this.palette;
    const m = this.materials;
    const g = this.geometries;
    const room = this.room;
    this.disposeOwnGeometries(room);
    room.clear();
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
    this.addPlanks(b);

    // Four walls; the ones between the camera and the room are left out (`updateWalls`), so the room
    // is always seen cut open toward the viewer, whichever way it is turned. What hangs on a wall
    // goes with it.
    const wall = m.matte(p.wall);
    const trim = m.matte(p.wallTrim);
    this.walls = [];
    const addWall = (out: THREE.Vector3, along: number, x: number, z: number): THREE.Group => {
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
      const inner = alongX ? width : depth;
      const skirting = new THREE.Mesh(alongX ? g.box(inner, 0.14, 0.05) : g.box(0.05, 0.14, inner), trim);
      skirting.position.set(x - out.x * 0.025, 0.07, z - out.z * 0.025);
      group.add(skirting);
      room.add(group);
      this.walls.push({ group, out });
      return group;
    };
    const backWall = addWall(new THREE.Vector3(0, 0, -1), width + WALL_THICKNESS * 2, cx, b.minZ);
    const leftWall = addWall(new THREE.Vector3(-1, 0, 0), depth, b.minX, cz);
    addWall(new THREE.Vector3(1, 0, 0), depth, b.maxX, cz);
    addWall(new THREE.Vector3(0, 0, 1), width + WALL_THICKNESS * 2, cx, b.maxZ);

    // Windows along the back wall, a clock between two of them.
    const windowCount = Math.max(1, Math.floor((width - 3) / 3.4));
    const spacing = (width - 2.6) / windowCount;
    for (let i = 0; i < windowCount; i += 1) {
      const win = buildWindow(1.4, 1.1, p, m, g);
      win.position.set(b.minX + 1.9 + spacing * (i + 0.5), 1.45, b.minZ);
      backWall.add(win);
    }
    const clock = buildClock(p, m, g);
    // Between the first two windows, or before the only one.
    const clockX = windowCount > 1 ? b.minX + 1.9 + spacing : b.minX + 1.0;
    clock.group.position.set(clockX, 2.05, b.minZ + 0.03);
    clock.update();
    backWall.add(clock.group);
    this.clock = clock;

    // On the left wall: a tall bookshelf, a picture and a cooler.
    const shelfWidth = Math.min(2.2, depth * 0.35);
    const shelf = buildBookshelf(shelfWidth, p, m, g);
    shelf.rotation.y = Math.PI / 2;
    shelf.position.set(b.minX, 0, b.minZ + 0.35 + shelfWidth / 2);
    room.add(shelf);
    const poster = buildPoster(3, m, g);
    poster.rotation.y = Math.PI / 2;
    poster.position.set(b.minX + 0.03, 1.65, b.minZ + 0.35 + shelfWidth + 1.0);
    if (poster.position.z < b.maxZ - 0.8) leftWall.add(poster);
    const cooler = buildCooler(m, g);
    cooler.position.set(b.minX + 0.4, 0, Math.min(b.maxZ - 0.6, b.minZ + 0.35 + shelfWidth + 2.1));
    if (cooler.position.z > b.minZ + shelfWidth + 1) room.add(cooler);
    room.add(this.place(buildBlob(this.blob, 0.9, 0.35, m), b.minX + 0.4, cooler.position.z));

    // Big plants in two corners.
    const corner = buildPlant(11, 3.2, m, g);
    corner.position.set(b.maxX - 0.55, 0, b.minZ + 0.55);
    room.add(corner);
    room.add(this.place(buildBlob(this.blob, 1.1, 0.4, m), b.maxX - 0.55, b.minZ + 0.55));
    const front = buildPlant(23, 2.6, m, g);
    front.position.set(b.minX + 0.5, 0, b.maxZ - 0.5);
    room.add(front);
    room.add(this.place(buildBlob(this.blob, 0.9, 0.4, m), b.minX + 0.5, b.maxZ - 0.5));

    // A rug and a frame under every desk.
    for (const desk of this.layout.desks) {
      const deskWidth = desk.maxX - desk.minX;
      const rug = buildRug(deskWidth + 1.6, SIDE_DEPTH * 2 + 2.4, p.rug, m);
      rug.position.x = (desk.minX + desk.maxX) / 2;
      rug.position.z = desk.z;
      room.add(rug);
      const frame = buildDeskFrame(desk.pairs, p, m, g);
      frame.position.set((desk.minX + desk.maxX) / 2, 0, desk.z);
      room.add(frame);
      const shadow = buildBlob(this.blob, 1, 0.28, m);
      shadow.scale.set(deskWidth + 0.6, SIDE_DEPTH * 2 + 0.6, 1);
      shadow.position.set((desk.minX + desk.maxX) / 2, 0.006, desk.z);
      room.add(shadow);
    }

    // In the evening a warm light hangs over every desk.
    if (p.night) {
      for (const desk of this.layout.desks) {
        const glow = new THREE.PointLight('#ffc98a', 9, 7, 1.6);
        glow.position.set((desk.minX + desk.maxX) / 2, 2.3, desk.z);
        room.add(glow);
      }
    }

    this.updateWalls();

    // The sun's shadow box covers the floor.
    if (this.sun) {
      const sun = this.sun;
      const reach = Math.max(width, depth) * 0.75 + 2;
      sun.position.set(cx + 6, 12, cz + 9);
      sun.target.position.set(cx, 0, cz);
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

  /** Faint lines between floor boards, along x. */
  private addPlanks(b: { minX: number; maxX: number; minZ: number; maxZ: number }): void {
    const line = this.materials.matte(this.palette.night ? '#252a37' : '#e2d5c0');
    const width = b.maxX - b.minX;
    for (let z = b.minZ + 0.6; z < b.maxZ - 0.1; z += 0.6) {
      const plank = new THREE.Mesh(this.geometries.box(1, 0.002, 0.018), line);
      plank.scale.x = width;
      plank.position.set((b.minX + b.maxX) / 2, 0.003, z);
      plank.receiveShadow = true;
      this.room.add(plank);
    }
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
    const plan = floorPlan(layout, this.floorBounds(layout));
    this.plan = plan;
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
      const look = lookOf(person.id, person.look);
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
      sitter.position.z = SIDE_DEPTH / 2 + 0.34;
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
      element.append(dot, name);
      const labelObject = new CSS2DObject(element);
      labelObject.center.set(0.5, 1);
      character.labelAnchor.add(labelObject);
      this.bubbles.anchor(person.id, character.labelAnchor);

      // The chair on the floor: the group turned for side -1 turns the sitter's offset with it.
      const home = homeOf(seat, group.position.z + seat.side * sitter.position.z, plan);
      const seated: Seated = {
        person, group, character, look, seed, desk, deskKey: deskKey(person.desk, person.arrangement), lookKey: lookKey(person.look),
        label: element, labelName: name, labelObject,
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
    this.bubbles.retain(people.map(person => person.id));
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

  private applyPerson(seat: Seated, person: OfficePerson, label: PersonLabel): void {
    if (person.state === 'idle' && seat.person.state !== 'idle') seat.idleSeen = this.now();
    seat.person = person;
    const figure = lookKey(person.look);
    if (figure !== seat.lookKey) {
      // The figure only: the desk, chair and mug keep the colours of the person's id.
      seat.look = lookOf(person.id, person.look);
      const character = buildCharacter(seat.look, this.materials, this.geometries, seat.seed);
      const sitter = seat.character.root.parent;
      seat.character.root.removeFromParent();
      seat.character.dispose();
      sitter?.add(character.root);
      character.labelAnchor.add(seat.labelObject);
      this.bubbles.anchor(person.id, character.labelAnchor);
      character.setState(person.state);
      // Where the old figure was: out in the room if it was walking.
      placeFigure(seat.follower.pose, seat.home, character);
      character.update(0, 10);
      seat.character = character;
      seat.lookKey = figure;
    }
    const key = deskKey(person.desk, person.arrangement);
    if (key !== seat.deskKey) {
      seat.desk.group.removeFromParent();
      seat.desk.dispose();
      seat.desk = this.buildDeskOf(seat.look, person, seat.seed);
      seat.group.add(seat.desk.group);
      seat.deskKey = key;
    }
    seat.character.setState(person.state);
    seat.desk.setState(person.state);
    seat.labelName.textContent = label.name;
    seat.label.title = label.title;
    seat.label.dataset.state = person.state satisfies OfficeState;
    seat.label.classList.toggle('office-name-you', person.you === true);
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
    this.placeCamera();
  }

  /**
   * Where the camera looks, and how wide and high the view must be at least, to show the whole room,
   * floor and walls, with a little air around it, seen from these angles.
   */
  private roomFrame(azimuth: number, elevation: number): { target: THREE.Vector3; width: number; height: number } {
    const b = this.floorBounds(this.layout);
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
   * Since when, on the server's clock, the person may get up for a walk: they are idle and nobody is
   * looking at their desk. Null while they may not.
   */
  private idleSince(seat: Seated): number | null {
    const person = seat.person;
    if (person.state !== 'idle' || person.id === this.focusId) return null;
    return person.since !== undefined && Number.isFinite(person.since) ? person.since / 1000 : seat.idleSeen;
  }

  private tick(time: number): void {
    if (this.disposed || !this.visible || !this.onScreen) return;
    const animate = !this.still;
    if (animate && time - this.lastDraw < FRAME_MS - 2) {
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
    if (animate || this.dirty) {
      for (const seat of this.seated.values()) {
        // Around and nobody looking at their desk: free to get up. Still, everyone sits.
        if (animate) {
          if (rejoin) seat.follower.joined = false;
          follow(seat.follower, seat.home, this.plan, seat.seed, now, this.idleSince(seat), delta);
        } else {
          settle(seat.follower, seat.home);
        }
        placeFigure(seat.follower.pose, seat.home, seat.character);
        seat.character.update(elapsed, delta);
        seat.desk.update(elapsed);
      }
      this.clock?.update();
      if (this.marker) {
        const ring = this.marker.children[0] as THREE.Mesh;
        const pulse = animate ? (Math.sin(elapsed * 2.4) + 1) / 2 : 0.5;
        (ring.material as THREE.MeshBasicMaterial).opacity = 0.45 + pulse * 0.4;
        ring.scale.setScalar(1 + pulse * 0.06);
      }
      this.renderer.render(this.scene, this.camera);
      this.labels.render(this.scene, this.camera);
      this.dirty = false;
    }
    if (animate) {
      // A camera glide above asks for a frame of its own (the controls' change event); drop it, or
      // every glide would leave one more loop running.
      cancelAnimationFrame(this.frame);
      this.frame = requestAnimationFrame(next => this.tick(next));
    }
  }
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
