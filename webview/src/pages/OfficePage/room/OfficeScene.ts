import * as THREE from 'three';
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js';
import { CSS2DObject, CSS2DRenderer } from 'three/examples/jsm/renderers/CSS2DRenderer.js';
import type { OfficePerson, OfficeState } from '../officeTypes';
import { Bubbles } from './bubbles';
import { DeskArranger, type ArrangeHandle, type ArrangeListener } from './arrange';
import { buildCharacter, type Character } from './character';
import { buildDesk, deskKey, type Desk } from './desk';
import { layoutFor, SEAT_WIDTH, SIDE_DEPTH, type Layout } from './layout';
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
  buildWindow,
  DESK_HEIGHT,
  type Clock,
  type Screens,
} from './props';
import { createWalker, floorPlan, homeOf, placeFigure, settleWalker, stepWalker, walkerRandom, type FloorPlan, type Home, type Walker } from './wander';

/**
 * The office room: a small diorama seen from above at an angle, one desk seat per person, drawn
 * with Three.js. The page owns the data; this class only draws it. It draws at most 30 frames a
 * second, none while the page is hidden or off screen, and a single still frame in `still` mode.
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
  walker: Walker;
}

const WALL_HEIGHT = 2.6;
const WALL_THICKNESS = 0.22;
const MARGIN_SIDE = 1.6;
const MARGIN_BACK = 1.7;
const MARGIN_FRONT = 1.1;
const FLOOR_THICKNESS = 0.32;
const FRAME_MS = 1000 / 30;
/** Where the camera looks from: right, above and in front of the room. */
const VIEW = new THREE.Vector3(1, 1.15, 1.25).normalize();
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
  private order: string[] = [];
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
  /** The middle of the view in camera space, which `fit` keeps off the axis. */
  private viewMiddle = new THREE.Vector2();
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
    this.controls.enableRotate = false;
    this.controls.enableDamping = false;
    this.controls.screenSpacePanning = true;
    this.controls.minZoom = 0.6;
    this.controls.maxZoom = MAX_ZOOM;
    this.controls.zoomSpeed = 0.8;
    this.controls.mouseButtons = { LEFT: THREE.MOUSE.PAN, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN };
    this.controls.touches = { ONE: THREE.TOUCH.PAN, TWO: THREE.TOUCH.DOLLY_PAN };
    this.controls.addEventListener('change', () => this.schedule(true));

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

  /** Seat these people; a list with the same ids only changes states and names. */
  setPeople(people: readonly OfficePerson[], label: (person: OfficePerson) => PersonLabel): void {
    if (this.disposed) return;
    const sorted = [...people].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
    const ids = sorted.map(person => person.id);
    const same = ids.length === this.order.length && ids.every((id, i) => id === this.order[i]);
    if (!same) {
      this.order = ids;
      this.seatEveryone(sorted, label);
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

  setOptions(options: SceneOptions): void {
    if (this.disposed) return;
    const palette = options.night ? NIGHT : DAY;
    const stillChanged = options.still !== this.still;
    this.still = options.still;
    this.bubbles.setStill(options.still);
    if (palette !== this.palette) {
      this.palette = palette;
      // Every colour of the room changes, so build it again with the people in it.
      const kept = this.order.flatMap(id => {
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

  /** Put the camera back where it starts. */
  resetView(): void {
    const arranging = this.arranging && this.seated.get(this.arranging.id);
    if (arranging) {
      this.aimArranging(arranging, !this.still);
      return;
    }
    this.focusId = null;
    this.focusGoal = null;
    this.fitted = false;
    this.controls.maxZoom = MAX_ZOOM;
    this.fit();
    this.schedule(true);
  }

  /** Bring the camera close to one person's desk, or back to the whole room with null. */
  focus(id: string | null): void {
    if (this.disposed || id === this.focusId) return;
    this.focusId = id;
    if (id === null) {
      this.resetView();
      return;
    }
    this.aimAt(id, !this.still);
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
    this.arranging = { id, frame: seat.group, desk: seat.desk, arranger, listener };
    // Seen from behind the chair, the owner's own head would hide the keyboard: the figure (and its
    // name tag) step out of the view until arranging ends.
    seat.character.root.visible = false;
    this.controls.enabled = false;
    this.aimArranging(seat, !this.still);
    return arranger;
  }

  /** Ends arranging; what was moved and not kept goes back where the desk was built with it. */
  stopArranging(): void {
    const arranging = this.arranging;
    if (!arranging) return;
    this.arranging = null;
    arranging.arranger.dispose();
    const owner = this.seated.get(arranging.id);
    if (owner) owner.character.root.visible = true;
    this.controls.enabled = true;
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
    // A figure drawn again (the room laid out anew, a new look) is drawn visible.
    seat.character.root.visible = false;
    if (seat.desk !== arranging.desk || seat.group !== arranging.frame) {
      arranging.arranger.attach(seat.group, seat.desk);
      arranging.frame = seat.group;
      arranging.desk = seat.desk;
      // A new layout of the room put the camera back on a whole seat.
      this.aimArranging(seat, false);
    }
  }

  /** Brings the desk top of a seat, and what stands on it, to fill {@link ARRANGE_FILL} of the view. */
  private aimArranging(seat: Seated, glide: boolean): void {
    this.camera.updateMatrixWorld();
    const inverse = this.camera.matrixWorldInverse;
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const corner = new THREE.Vector3();
    for (const x of [-SEAT_WIDTH / 2, SEAT_WIDTH / 2]) {
      for (const y of [DESK_HEIGHT, DESK_HEIGHT + ARRANGE_HEIGHT]) {
        for (const z of [-SIDE_DEPTH / 2, SIDE_DEPTH / 2]) {
          seat.group.localToWorld(corner.set(x, y, z)).applyMatrix4(inverse);
          minX = Math.min(minX, corner.x);
          maxX = Math.max(maxX, corner.x);
          minY = Math.min(minY, corner.y);
          maxY = Math.max(maxY, corner.y);
        }
      }
    }
    const share = Math.min(
      (this.camera.right - this.camera.left) / Math.max(0.01, maxX - minX),
      (this.camera.top - this.camera.bottom) / Math.max(0.01, maxY - minY),
    );
    const zoom = Math.max(FOCUS_ZOOM, share * ARRANGE_FILL);
    const middle = new THREE.Vector3(0, DESK_HEIGHT + ARRANGE_HEIGHT / 2, 0);
    seat.group.localToWorld(middle);
    const right = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 0);
    const up = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 1);
    const raise = ((this.camera.top - this.camera.bottom) / zoom) * ARRANGE_RAISE;
    const target = middle
      .addScaledVector(right, -this.viewMiddle.x)
      .addScaledVector(up, -this.viewMiddle.y - raise);
    this.controls.maxZoom = Math.max(MAX_ZOOM, zoom);
    this.focusGoal = { target, zoom };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  private aimAt(id: string, glide: boolean): void {
    const seat = this.seated.get(id);
    if (!seat) return;
    const desk = new THREE.Vector3(0, DESK_HEIGHT, 0.1);
    seat.group.localToWorld(desk);
    // The view's middle is off the camera's axis, so the target moves by that much the other way.
    const right = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 0);
    const up = new THREE.Vector3().setFromMatrixColumn(this.camera.matrixWorld, 1);
    const target = desk
      .addScaledVector(right, -this.viewMiddle.x)
      .addScaledVector(up, -this.viewMiddle.y);
    this.focusGoal = { target, zoom: FOCUS_ZOOM };
    if (!glide) this.stepFocus(1);
    this.schedule(true);
  }

  /** Moves the camera `share` of the way to the focus goal. */
  private stepFocus(share: number): void {
    const goal = this.focusGoal;
    if (!goal) return;
    const target = this.controls.target.clone().lerp(goal.target, share);
    this.controls.target.copy(target);
    this.camera.position.copy(target).addScaledVector(VIEW, CAMERA_DISTANCE);
    this.camera.zoom += (goal.zoom - this.camera.zoom) * share;
    if (share >= 1 || (target.distanceTo(goal.target) < 0.005 && Math.abs(goal.zoom - this.camera.zoom) < 0.005)) {
      this.controls.target.copy(goal.target);
      this.camera.position.copy(goal.target).addScaledVector(VIEW, CAMERA_DISTANCE);
      this.camera.zoom = goal.zoom;
      this.focusGoal = null;
    }
    this.camera.updateProjectionMatrix();
    this.controls.update();
    // Back from arranging, the zoom the user may reach comes down with the camera.
    if (!this.arranging) this.controls.maxZoom = Math.max(MAX_ZOOM, Math.min(this.controls.maxZoom, this.camera.zoom));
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
    const slab = new THREE.Mesh(g.roundBox(width + WALL_THICKNESS, FLOOR_THICKNESS, depth + WALL_THICKNESS, 0.12), m.matte(p.wallTrim));
    slab.position.set(cx - WALL_THICKNESS / 2, -FLOOR_THICKNESS / 2 - 0.001, cz - WALL_THICKNESS / 2);
    slab.receiveShadow = true;
    room.add(slab);
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(width, depth), m.matte(p.floor));
    floor.rotation.x = -Math.PI / 2;
    floor.position.set(cx, 0.001, cz);
    floor.receiveShadow = true;
    room.add(floor);
    this.addPlanks(b);

    // Two walls at the back and on the left, as in a room cut open toward the viewer.
    const wall = m.matte(p.wall);
    const back = new THREE.Mesh(g.box(width + WALL_THICKNESS, WALL_HEIGHT, WALL_THICKNESS), wall);
    back.position.set(cx - WALL_THICKNESS / 2, WALL_HEIGHT / 2, b.minZ - WALL_THICKNESS / 2);
    back.receiveShadow = true;
    back.castShadow = true;
    room.add(back);
    const left = new THREE.Mesh(g.box(WALL_THICKNESS, WALL_HEIGHT, depth), wall);
    left.position.set(b.minX - WALL_THICKNESS / 2, WALL_HEIGHT / 2, cz);
    left.receiveShadow = true;
    left.castShadow = true;
    room.add(left);
    const trim = m.matte(p.wallTrim);
    const backTrim = new THREE.Mesh(g.box(width, 0.14, 0.05), trim);
    backTrim.position.set(cx, 0.07, b.minZ + 0.025);
    room.add(backTrim);
    const leftTrim = new THREE.Mesh(g.box(0.05, 0.14, depth), trim);
    leftTrim.position.set(b.minX + 0.025, 0.07, cz);
    room.add(leftTrim);

    // Windows along the back wall, a clock between two of them.
    const windowCount = Math.max(1, Math.floor((width - 3) / 3.4));
    const spacing = (width - 2.6) / windowCount;
    for (let i = 0; i < windowCount; i += 1) {
      const win = buildWindow(1.4, 1.1, p, m, g);
      win.position.set(b.minX + 1.9 + spacing * (i + 0.5), 1.45, b.minZ);
      room.add(win);
    }
    const clock = buildClock(p, m, g);
    // Between the first two windows, or before the only one.
    const clockX = windowCount > 1 ? b.minX + 1.9 + spacing : b.minX + 1.0;
    clock.group.position.set(clockX, 2.05, b.minZ + 0.03);
    clock.update();
    room.add(clock.group);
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
    if (poster.position.z < b.maxZ - 0.8) room.add(poster);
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

  private seatEveryone(people: OfficePerson[], label: (person: OfficePerson) => PersonLabel): void {
    for (const seat of this.seated.values()) {
      seat.labelObject.removeFromParent();
      seat.desk.dispose();
      seat.character.dispose();
    }
    this.seated.clear();
    this.disposeOwnGeometries(this.people);
    this.people.clear();
    const layout = layoutFor(people.length);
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

    // Empty places at the end of a desk get a bare top.
    for (const desk of layout.desks) {
      const used = layout.seats.filter(s => s.desk === desk.desk).length;
      for (let place = used; place < desk.pairs * 2; place += 1) {
        const pair = Math.floor(place / 2);
        const side = place % 2 === 0 ? 1 : -1;
        const top = buildDeskTop(p.deskEmpty, m, g);
        const holder = new THREE.Group();
        holder.position.set(desk.minX + (pair + 0.5) * SEAT_WIDTH, 0, desk.z + side * SIDE_DEPTH / 2);
        holder.add(top);
        this.people.add(holder);
      }
    }

    people.forEach((person, index) => {
      const seat = layout.seats[index];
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
        home, walker: createWalker(home, walkerRandom(seed)),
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
      placeFigure(seat.walker, seat.home, character);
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

  /** Frame the whole room: its floor and walls fill the view with a little air around them. */
  private fit(): void {
    const width = Math.max(1, this.container.clientWidth);
    const height = Math.max(1, this.container.clientHeight);
    const b = this.floorBounds(this.layout);
    const center = new THREE.Vector3((b.minX + b.maxX) / 2, 0.6, (b.minZ + b.maxZ) / 2);
    const distance = CAMERA_DISTANCE;
    this.camera.position.copy(center).addScaledVector(VIEW, distance);
    this.camera.up.set(0, 1, 0);
    this.camera.lookAt(center);
    this.camera.updateMatrixWorld();
    const inverse = this.camera.matrixWorldInverse;
    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const corner = new THREE.Vector3();
    for (const x of [b.minX - WALL_THICKNESS, b.maxX]) {
      for (const y of [-FLOOR_THICKNESS, WALL_HEIGHT]) {
        for (const z of [b.minZ - WALL_THICKNESS, b.maxZ]) {
          corner.set(x, y, z).applyMatrix4(inverse);
          minX = Math.min(minX, corner.x);
          maxX = Math.max(maxX, corner.x);
          minY = Math.min(minY, corner.y);
          maxY = Math.max(maxY, corner.y);
        }
      }
    }
    const pad = 1.08;
    const roomWidth = (maxX - minX) * pad;
    const roomHeight = (maxY - minY) * pad;
    const aspect = width / height;
    let viewWidth = roomWidth;
    let viewHeight = roomWidth / aspect;
    if (viewHeight < roomHeight) {
      viewHeight = roomHeight;
      viewWidth = roomHeight * aspect;
    }
    const midX = (minX + maxX) / 2;
    const midY = (minY + maxY) / 2;
    this.viewMiddle.set(midX, midY);
    this.camera.left = midX - viewWidth / 2;
    this.camera.right = midX + viewWidth / 2;
    this.camera.top = midY + viewHeight / 2;
    this.camera.bottom = midY - viewHeight / 2;
    this.camera.near = 1;
    this.camera.far = distance * 2;
    if (!this.fitted) {
      this.camera.zoom = 1;
      this.controls.target.copy(center);
      this.fitted = true;
    }
    this.camera.updateProjectionMatrix();
    this.controls.update();
  }

  /** Ask for a frame; `now` draws one even in still mode (the camera moved). */
  private schedule(now = false): void {
    if (this.disposed) return;
    if (now) this.dirty = true;
    cancelAnimationFrame(this.frame);
    if (!this.visible || !this.onScreen) return;
    this.frame = requestAnimationFrame(time => this.tick(time));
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
    const elapsed = animate ? this.timer.getElapsed() : 0;
    if (this.focusGoal) this.stepFocus(animate ? 1 - Math.exp(-delta * 5) : 1);
    if (animate || this.dirty) {
      for (const seat of this.seated.values()) {
        // Around and nobody looking at their desk: free to get up. Still, everyone sits.
        if (animate) stepWalker(seat.walker, seat.home, this.plan, delta, seat.person.state === 'idle' && seat.person.id !== this.focusId);
        else settleWalker(seat.walker, seat.home);
        placeFigure(seat.walker, seat.home, seat.character);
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
