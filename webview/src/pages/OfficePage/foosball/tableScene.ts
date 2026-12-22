import * as THREE from 'three';
import { RoomEnvironment } from 'three/examples/jsm/environments/RoomEnvironment.js';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { BALL, FOOT_X, FOOT_Z, GOAL, HALF_X, HALF_Z, MAN, ROD_HEIGHT, RODS, WIN, type Game, type Side } from './sim';

/**
 * The foosball table up close, as the one who plays sees it: their own handles at the front, attacking to
 * the right on either side of the table. It draws what it is given and decides nothing.
 */

/** Red starts a match and blue answers, as on the office's own table. */
export const TEAM_COLORS = ['#e2574c', '#3f74e6'] as const;
const WOOD = '#8a5a36';
const WALL = 0.035;
const WALL_TOP = 0.105;
const HANDLE = 0.11;
const CONFETTI = 70;
const FIELD = 34;

interface Piece {
  x: number;
  y: number;
  z: number;
  vx: number;
  vy: number;
  vz: number;
  spin: number;
}

export class TableScene {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.PerspectiveCamera(FIELD, 1, 0.05, 10);
  private readonly rods: THREE.Group[] = [];
  private readonly ball: THREE.Mesh;
  private readonly beads: [THREE.Mesh[], THREE.Mesh[]] = [[], []];
  private readonly confetti: THREE.InstancedMesh;
  private readonly pieces: Piece[] = [];
  private confettiLeft = 0;
  private readonly owned: { dispose(): void }[] = [];
  private readonly resizeObserver: ResizeObserver;
  private readonly last = { x: 0, z: 0 };
  private readonly axis = new THREE.Vector3();
  private readonly turn = new THREE.Quaternion();
  private readonly spot = new THREE.Object3D();

  constructor(private readonly container: HTMLElement, private readonly side: Side) {
    this.renderer = new THREE.WebGLRenderer({ antialias: true });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    this.renderer.toneMapping = THREE.NeutralToneMapping;
    this.renderer.shadowMap.enabled = true;
    this.renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    this.renderer.domElement.style.display = 'block';
    container.appendChild(this.renderer.domElement);
    this.scene.background = new THREE.Color('#1b2029');

    const pmrem = new THREE.PMREMGenerator(this.renderer);
    const environment = new RoomEnvironment();
    const target = pmrem.fromScene(environment, 0.04);
    environment.dispose();
    pmrem.dispose();
    this.scene.environment = target.texture;
    this.scene.environmentIntensity = 0.45;
    this.owned.push(target);

    // One lamp over the table, as over every good one.
    const lamp = new THREE.DirectionalLight('#fff3de', 2.4);
    lamp.position.set(-0.45, 1.7, 0.5 * this.toMe);
    lamp.castShadow = true;
    lamp.shadow.mapSize.set(2048, 2048);
    lamp.shadow.radius = 5;
    lamp.shadow.bias = -0.0004;
    lamp.shadow.normalBias = 0.004;
    Object.assign(lamp.shadow.camera, { left: -0.95, right: 0.95, top: 0.95, bottom: -0.95, near: 0.5, far: 3.5 });
    this.scene.add(lamp);

    this.buildTable();
    this.ball = this.buildBall();
    this.confetti = this.buildConfetti();
    this.resizeObserver = new ResizeObserver(() => this.resize());
    this.resizeObserver.observe(container);
    this.resize();
  }

  /** The way along z to the one who plays. */
  private get toMe(): 1 | -1 {
    return this.side === 0 ? 1 : -1;
  }

  /** The picture of the game, `seconds` after the last; the ball where `ball` says. */
  render(game: Game, ball: { x: number; z: number }, seconds: number): void {
    RODS.forEach((spec, i) => {
      const { z, angle } = game.rods[i];
      this.rods[i].position.z = z;
      this.rods[i].rotation.z = spec.side === 0 ? angle : -angle;
    });
    const dx = ball.x - this.last.x;
    const dz = ball.z - this.last.z;
    const way = Math.hypot(dx, dz);
    if (way > 1e-6 && way < 0.2) {
      this.axis.set(dz / way, 0, -dx / way);
      this.ball.quaternion.premultiply(this.turn.setFromAxisAngle(this.axis, way / BALL));
    }
    this.last.x = ball.x;
    this.last.z = ball.z;
    // Out of the goal it falls into the box behind it.
    this.ball.position.set(ball.x, Math.abs(ball.x) > HALF_X + 0.01 ? BALL - 0.02 : BALL, ball.z);
    this.ball.visible = game.phase !== 'serve' || game.left < 0.7;
    for (const side of [0, 1] as const) {
      this.beads[side].forEach((bead, i) => {
        const to = beadAt(i, i < game.score[side]) * (side === 0 ? 1 : -1);
        bead.position.z += (to - bead.position.z) * (1 - Math.exp(-seconds * 9));
      });
    }
    this.moveConfetti(seconds);
    this.renderer.render(this.scene, this.camera);
  }

  /** Paper in the air over the goal a ball went into. */
  celebrate(scorer: Side): void {
    this.confettiLeft = 2.4;
    this.confetti.visible = true;
    for (let i = 0; i < CONFETTI; i += 1) {
      const round = Math.random() * Math.PI * 2;
      const out = 0.1 + Math.random() * 0.35;
      this.pieces[i] = {
        x: (scorer === 0 ? 1 : -1) * HALF_X, y: 0.1, z: (Math.random() - 0.5) * GOAL,
        vx: Math.cos(round) * out - (scorer === 0 ? 0.25 : -0.25), vy: 0.7 + Math.random() * 0.8, vz: Math.sin(round) * out,
        spin: Math.random() * 12,
      };
    }
  }

  /**
   * Where a pointer at `clientY` holds the rods, -1 to 1 along z: the pitch as it is on the screen,
   * a little inside its walls, so a hand need not go to the edge for the last of the way.
   */
  slideAt(clientY: number): number {
    const box = this.renderer.domElement.getBoundingClientRect();
    const height = (z: number) => {
      const at = new THREE.Vector3(0, ROD_HEIGHT, z).project(this.camera);
      return box.top + ((1 - at.y) / 2) * box.height;
    };
    const near = height(HALF_Z * 0.7 * this.toMe);
    const far = height(-HALF_Z * 0.7 * this.toMe);
    const share = ((clientY - far) / Math.max(1, near - far)) * 2 - 1;
    return Math.max(-1, Math.min(1, share)) * this.toMe;
  }

  dispose(): void {
    this.resizeObserver.disconnect();
    this.scene.traverse(object => {
      const mesh = object as Partial<THREE.Mesh> & { dispose?: () => void };
      mesh.geometry?.dispose();
      if (object instanceof THREE.InstancedMesh) object.dispose();
    });
    for (const thing of this.owned) thing.dispose();
    this.renderer.dispose();
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
  }

  private resize(): void {
    const width = Math.max(1, this.container.clientWidth);
    const height = Math.max(1, this.container.clientHeight);
    this.renderer.setSize(width, height);
    this.camera.aspect = width / height;
    // As near as shows the whole table with the handles, whatever the window's shape.
    const tan = Math.tan((FIELD / 2) * (Math.PI / 180));
    const away = Math.max(0.76 / (tan * this.camera.aspect), 0.5 / tan) + 0.1;
    this.camera.position.set(0, away * 0.88, away * 0.475 * this.toMe);
    this.camera.lookAt(0, 0, 0.03 * this.toMe);
    this.camera.updateProjectionMatrix();
  }

  private material(options: THREE.MeshStandardMaterialParameters): THREE.MeshStandardMaterial {
    const material = new THREE.MeshStandardMaterial({ roughness: 0.6, ...options });
    this.owned.push(material);
    return material;
  }

  private box(material: THREE.Material, x: number, y: number, z: number, atX: number, atY: number, atZ: number): THREE.Mesh {
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(x, y, z), material);
    mesh.position.set(atX, atY, atZ);
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    this.scene.add(mesh);
    return mesh;
  }

  private buildTable(): void {
    const grass = new THREE.CanvasTexture(drawPitch());
    grass.colorSpace = THREE.SRGBColorSpace;
    grass.anisotropy = 8;
    this.owned.push(grass);
    const pitch = new THREE.Mesh(new THREE.PlaneGeometry(HALF_X * 2, HALF_Z * 2), this.material({ map: grass, roughness: 0.55 }));
    pitch.rotation.x = -Math.PI / 2;
    pitch.receiveShadow = true;
    this.scene.add(pitch);

    const wood = this.material({ color: WOOD, roughness: 0.42 });
    const rim = this.material({ color: '#5c3a22', roughness: 0.35 });
    const dark = this.material({ color: '#14171c', roughness: 0.9 });
    const deep = WALL_TOP + 0.09;
    const mid = WALL_TOP - deep / 2;
    const long = (HALF_X + 0.075) * 2;
    for (const z of [-1, 1]) {
      this.box(wood, long, deep, WALL, 0, mid, z * (HALF_Z + WALL / 2));
      this.box(rim, long, 0.008, WALL + 0.012, 0, WALL_TOP + 0.004, z * (HALF_Z + WALL / 2));
    }
    const across = HALF_Z - GOAL;
    for (const x of [-1, 1]) {
      for (const z of [-1, 1]) {
        this.box(wood, 0.075, deep, across, x * (HALF_X + 0.0375), mid, z * (GOAL + across / 2));
        this.box(rim, 0.075, 0.008, across, x * (HALF_X + 0.0375), WALL_TOP + 0.004, z * (GOAL + across / 2));
      }
      // The goal: open from above, dark behind, a white frame.
      this.box(dark, 0.062, 0.01, GOAL * 2, x * (HALF_X + 0.031), -0.025, 0);
      this.box(wood, 0.013, deep, GOAL * 2, x * (HALF_X + 0.0685), mid, 0);
      const white = this.material({ color: '#f3f1ea', roughness: 0.4 });
      for (const z of [-1, 1]) this.box(white, 0.008, 0.075, 0.006, x * (HALF_X + 0.003), 0.0375, z * GOAL);
      this.box(white, 0.008, 0.006, GOAL * 2 + 0.006, x * (HALF_X + 0.003), 0.078, 0);
    }
    this.box(dark, long, 0.02, (HALF_Z + WALL) * 2, 0, WALL_TOP - deep - 0.01, 0);
    for (const x of [-1, 1]) for (const z of [-1, 1]) this.box(rim, 0.07, 0.7, 0.07, x * HALF_X, -0.42, z * (HALF_Z - 0.02));
    const floor = new THREE.Mesh(new THREE.CircleGeometry(3, 48), this.material({ color: '#2a313d', roughness: 0.95 }));
    floor.rotation.x = -Math.PI / 2;
    floor.position.y = -0.77;
    floor.receiveShadow = true;
    this.scene.add(floor);
    this.buildRods();
    this.buildBeads(rim);
  }

  private buildRods(): void {
    const steel = this.material({ color: '#d5d9df', metalness: 1, roughness: 0.22 });
    const rubber = this.material({ color: '#17191d', roughness: 0.75 });
    const skin = this.material({ color: '#f0c8a0', roughness: 0.6 });
    const shirts = TEAM_COLORS.map(color => this.material({ color, roughness: 0.38 }));
    const figure = manGeometry();
    const head = new THREE.SphereGeometry(0.0105, 14, 10).translate(0, 0.028, 0);
    for (const spec of RODS) {
      const group = new THREE.Group();
      group.position.set(spec.x, ROD_HEIGHT, 0);
      const front = spec.side === 0 ? 1 : -1;
      const reach = HALF_Z + WALL + spec.range + 0.012;
      const rod = new THREE.Mesh(new THREE.CylinderGeometry(0.0065, 0.0065, reach * 2, 12).rotateX(Math.PI / 2), steel);
      const grip = new THREE.Mesh(new THREE.CapsuleGeometry(0.015, HANDLE - 0.03, 6, 14).rotateX(Math.PI / 2), rubber);
      grip.position.z = front * (reach + HANDLE / 2 - 0.01);
      const ring = new THREE.Mesh(new THREE.CylinderGeometry(0.0165, 0.0165, 0.012, 16).rotateX(Math.PI / 2), shirts[spec.side]);
      ring.position.z = front * (reach + 0.006);
      const cap = new THREE.Mesh(new THREE.SphereGeometry(0.01, 12, 8), rubber);
      cap.position.z = -front * reach;
      group.add(rod, grip, ring, cap);
      for (const [geometry, material] of [[figure, shirts[spec.side]], [head, skin]] as const) {
        const men = new THREE.InstancedMesh(geometry, material, spec.men.length);
        spec.men.forEach((z, i) => men.setMatrixAt(i, new THREE.Matrix4().makeTranslation(0, 0, z)));
        group.add(men);
      }
      for (const z of [spec.men[0] - 0.03, spec.men[spec.men.length - 1] + 0.03]) {
        const stop = new THREE.Mesh(new THREE.CylinderGeometry(0.0105, 0.0105, 0.012, 12).rotateX(Math.PI / 2), rubber);
        stop.position.z = z;
        group.add(stop);
      }
      group.traverse(object => {
        object.castShadow = true;
        object.receiveShadow = true;
      });
      this.rods.push(group);
      this.scene.add(group);
    }
  }

  /** The score as beads on the end walls: each side's own at its own goal, slid over as it scores. */
  private buildBeads(rail: THREE.Material): void {
    for (const side of [0, 1] as const) {
      const x = (side === 0 ? -1 : 1) * (HALF_X + 0.0685);
      const wire = new THREE.Mesh(new THREE.CylinderGeometry(0.003, 0.003, HALF_Z * 1.5, 8).rotateX(Math.PI / 2), rail);
      wire.position.set(x, WALL_TOP + 0.024, 0);
      this.scene.add(wire);
      const paint = this.material({ color: TEAM_COLORS[side], roughness: 0.3 });
      for (let i = 0; i < WIN; i += 1) {
        const bead = new THREE.Mesh(new THREE.CylinderGeometry(0.0125, 0.0125, 0.021, 18).rotateX(Math.PI / 2), paint);
        bead.position.set(x, WALL_TOP + 0.024, beadAt(i, false) * (side === 0 ? 1 : -1));
        bead.castShadow = true;
        this.beads[side].push(bead);
        this.scene.add(bead);
      }
    }
  }

  private buildBall(): THREE.Mesh {
    const skin = new THREE.CanvasTexture(drawBall());
    skin.colorSpace = THREE.SRGBColorSpace;
    this.owned.push(skin);
    const ball = new THREE.Mesh(new THREE.SphereGeometry(BALL, 28, 20), this.material({ map: skin, roughness: 0.35 }));
    ball.castShadow = true;
    this.scene.add(ball);
    return ball;
  }

  private buildConfetti(): THREE.InstancedMesh {
    const paper = this.material({ color: '#ffffff', side: THREE.DoubleSide, roughness: 0.8 });
    const mesh = new THREE.InstancedMesh(new THREE.PlaneGeometry(0.014, 0.009), paper, CONFETTI);
    const colors = [...TEAM_COLORS, '#f7c948', '#3fb468', '#ffffff'].map(color => new THREE.Color(color));
    for (let i = 0; i < CONFETTI; i += 1) mesh.setColorAt(i, colors[i % colors.length]);
    mesh.visible = false;
    mesh.frustumCulled = false;
    this.scene.add(mesh);
    return mesh;
  }

  private moveConfetti(seconds: number): void {
    if (!this.confetti.visible) return;
    this.confettiLeft -= seconds;
    if (this.confettiLeft <= 0) {
      this.confetti.visible = false;
      return;
    }
    const drag = Math.exp(-1.6 * seconds);
    this.pieces.forEach((piece, i) => {
      piece.vy = (piece.vy - 1.7 * seconds) * drag;
      piece.x += piece.vx * seconds;
      piece.z += piece.vz * seconds;
      piece.y = Math.max(0.003, piece.y + piece.vy * seconds);
      piece.spin += seconds * 7;
      this.spot.position.set(piece.x, piece.y, piece.z);
      this.spot.rotation.set(piece.spin, piece.spin * 0.7, i);
      this.spot.scale.setScalar(Math.min(1, this.confettiLeft * 2));
      this.spot.updateMatrix();
      this.confetti.setMatrixAt(i, this.spot.matrix);
    });
    this.confetti.instanceMatrix.needsUpdate = true;
  }
}

/** Where bead `i` hangs on its wire: at one end until it counts, at the other once it does. */
function beadAt(i: number, counts: boolean): number {
  return counts ? HALF_Z * 0.68 - i * 0.023 : -HALF_Z * 0.68 + (WIN - 1 - i) * 0.023;
}

/** A man on a rod, his foot exactly where the game has it: the rod at the origin, hanging down. */
function manGeometry(): THREE.BufferGeometry {
  const parts = [
    new THREE.BoxGeometry(FOOT_X * 2, 0.02, FOOT_Z * 2).translate(0, -MAN + 0.01, 0),
    new THREE.CylinderGeometry(0.0075, 0.0085, 0.032, 10).translate(0, -MAN + 0.034, 0),
    new THREE.CylinderGeometry(0.0115, 0.0085, 0.034, 12).scale(0.9, 1, 1.15).translate(0, 0.001, 0),
  ];
  const merged = mergeGeometries(parts);
  for (const part of parts) part.dispose();
  return merged;
}

function canvas(width: number, height: number): [HTMLCanvasElement, CanvasRenderingContext2D] {
  const element = document.createElement('canvas');
  element.width = width;
  element.height = height;
  const context = element.getContext('2d');
  if (!context) throw new Error('no 2d canvas');
  return [element, context];
}

/** The pitch from above: mown stripes and its lines. */
function drawPitch(): HTMLCanvasElement {
  const scale = 1700;
  const width = Math.round(HALF_X * 2 * scale);
  const height = Math.round(HALF_Z * 2 * scale);
  const [element, c] = canvas(width, height);
  for (let i = 0; i < 12; i += 1) {
    c.fillStyle = i % 2 === 0 ? '#2f9a58' : '#2a8d50';
    c.fillRect((i * width) / 12, 0, width / 12 + 1, height);
  }
  c.strokeStyle = 'rgba(255,255,255,0.82)';
  c.lineWidth = 7;
  c.strokeRect(14, 14, width - 28, height - 28);
  c.beginPath();
  c.moveTo(width / 2, 14);
  c.lineTo(width / 2, height - 14);
  c.moveTo(width / 2 + 0.085 * scale, height / 2);
  c.arc(width / 2, height / 2, 0.085 * scale, 0, Math.PI * 2);
  c.stroke();
  const box = 0.11 * scale;
  const wide = 0.17 * scale;
  c.strokeRect(14, height / 2 - wide, box, wide * 2);
  c.strokeRect(width - 14 - box, height / 2 - wide, box, wide * 2);
  c.fillStyle = 'rgba(255,255,255,0.9)';
  c.beginPath();
  c.arc(width / 2, height / 2, 12, 0, Math.PI * 2);
  c.fill();
  return element;
}

/** A white ball with dark spots, so it is seen to roll. */
function drawBall(): HTMLCanvasElement {
  const [element, c] = canvas(256, 128);
  c.fillStyle = '#fbf8ef';
  c.fillRect(0, 0, 256, 128);
  c.fillStyle = '#3a3f48';
  for (const [x, y, wide] of [[32, 64, 15], [96, 40, 16], [96, 100, 19], [160, 64, 15], [224, 34, 17], [224, 98, 18], [128, 4, 70]] as const) {
    c.beginPath();
    c.ellipse(x, y, wide, 13, 0, 0, Math.PI * 2);
    c.fill();
  }
  return element;
}
