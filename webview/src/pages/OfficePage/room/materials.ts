import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

/**
 * The room's colours, day (light theme) and evening (dark theme), and one material per colour so a
 * room of fifty people shares a few dozen materials.
 */
export interface RoomPalette {
  background: string;
  /** Under the boards of the floor, seen between them, and the boards' own shades. */
  floor: string;
  boards: readonly string[];
  /** The rugs under the desks and their borders, and the lounge's carpet. */
  rug: string;
  rugEdge: string;
  carpet: string;
  wall: string;
  wallTrim: string;
  /** The panelling on the lower half of the walls, and its battens and rail. */
  accent: string;
  accentTrim: string;
  /** The shades of the lamps over the desks. */
  lamp: string;
  deskLeg: string;
  deskEmpty: string;
  wood: string;
  hemiSky: string;
  hemiGround: string;
  hemiIntensity: number;
  sun: string;
  sunIntensity: number;
  ambient: number;
  windowSky: [string, string];
  night: boolean;
}

export const DAY: RoomPalette = {
  background: '#efe5d6',
  floor: '#c2a884',
  boards: ['#e8d3b1', '#e1c9a3', '#ecdabb', '#dcc198'],
  rug: '#d2c5ec',
  rugEdge: '#b19ddb',
  carpet: '#c7d2cc',
  wall: '#f4ecdf',
  wallTrim: '#e3d6c2',
  accent: '#a9bfb0',
  accentTrim: '#94ad9d',
  lamp: '#3f6b5f',
  deskLeg: '#2f343c',
  deskEmpty: '#e7e1d6',
  wood: '#8a5a3c',
  hemiSky: '#fff7ec',
  hemiGround: '#d9c7ab',
  hemiIntensity: 1.25,
  sun: '#fff1dc',
  sunIntensity: 2.1,
  ambient: 0.35,
  windowSky: ['#bfe3ff', '#eaf6ff'],
  night: false,
};

export const NIGHT: RoomPalette = {
  background: '#171a24',
  floor: '#2f2834',
  boards: ['#54454c', '#4c3f48', '#5b4a50', '#483b44'],
  rug: '#5d4b86',
  rugEdge: '#7d67ad',
  carpet: '#444560',
  wall: '#4b4560',
  wallTrim: '#393349',
  accent: '#3c4c63',
  accentTrim: '#4a5c76',
  lamp: '#2f5a55',
  deskLeg: '#1d2028',
  deskEmpty: '#5b5f70',
  wood: '#5b3d2b',
  hemiSky: '#a7b4ff',
  hemiGround: '#3a2d3a',
  hemiIntensity: 0.85,
  sun: '#b9c4ff',
  sunIntensity: 0.75,
  ambient: 0.32,
  windowSky: ['#0f1730', '#2b3966'],
  night: true,
};

export class Materials {
  private readonly cache = new Map<string, THREE.Material>();
  private readonly owned: THREE.Material[] = [];

  /** A matte, slightly soft surface: the room's clay look. */
  matte(color: string, flat = false): THREE.MeshStandardMaterial {
    const key = `m:${color}:${flat ? 1 : 0}`;
    let material = this.cache.get(key) as THREE.MeshStandardMaterial | undefined;
    if (!material) {
      material = new THREE.MeshStandardMaterial({ color, roughness: 0.82, metalness: 0, flatShading: flat });
      this.cache.set(key, material);
    }
    return material;
  }

  /** A polished metal or glazed surface: a trophy, a bottle, a machine. */
  shiny(color: string): THREE.MeshStandardMaterial {
    const key = `s:${color}`;
    let material = this.cache.get(key) as THREE.MeshStandardMaterial | undefined;
    if (!material) {
      material = new THREE.MeshStandardMaterial({ color, roughness: 0.32, metalness: 0.55 });
      this.cache.set(key, material);
    }
    return material;
  }

  /** A cut stone: glossy, and lit a little from within so it shows in a dim room. */
  jewel(color: string): THREE.MeshStandardMaterial {
    const key = `j:${color}`;
    let material = this.cache.get(key) as THREE.MeshStandardMaterial | undefined;
    if (!material) {
      material = new THREE.MeshStandardMaterial({ color, emissive: color, emissiveIntensity: 0.35, roughness: 0.18, metalness: 0.1 });
      this.cache.set(key, material);
    }
    return material;
  }

  /** A lit surface that ignores the lights: screens, lamp shades at night. */
  glow(color: string): THREE.MeshBasicMaterial {
    const key = `g:${color}`;
    let material = this.cache.get(key) as THREE.MeshBasicMaterial | undefined;
    if (!material) {
      material = new THREE.MeshBasicMaterial({ color });
      this.cache.set(key, material);
    }
    return material;
  }

  /** A material made once per key and shared, as a pattern every figure in one kit wears; disposed with the rest. */
  shared<T extends THREE.Material>(key: string, make: () => T): T {
    const name = `x:${key}`;
    let material = this.cache.get(name) as T | undefined;
    if (!material) {
      material = make();
      this.cache.set(name, material);
    }
    return material;
  }

  /** A material of one object only (its own texture or opacity); disposed with the rest. */
  own<T extends THREE.Material>(material: T): T {
    this.owned.push(material);
    return material;
  }

  /** The materials made with {@link own} while `build` ran, to {@link release} when that is built again. */
  collect(build: () => void): THREE.Material[] {
    const before = this.owned.length;
    build();
    return this.owned.slice(before);
  }

  /** Disposes one material made with {@link own} before the rest: a desk built again. */
  release(material: THREE.Material): void {
    const index = this.owned.indexOf(material);
    if (index < 0) return;
    this.owned.splice(index, 1);
    (material as THREE.MeshBasicMaterial).map?.dispose();
    material.dispose();
  }

  dispose(): void {
    for (const material of this.cache.values()) {
      (material as THREE.MeshBasicMaterial).map?.dispose();
      material.dispose();
    }
    for (const material of this.owned) {
      const map = (material as THREE.MeshBasicMaterial).map;
      map?.dispose();
      material.dispose();
    }
    this.cache.clear();
    this.owned.length = 0;
  }
}

/** Shared geometries by name, so a hundred chairs are one geometry each part. */
export class Geometries {
  private readonly cache = new Map<string, THREE.BufferGeometry>();

  get<T extends THREE.BufferGeometry>(key: string, make: () => T): T {
    let geometry = this.cache.get(key) as T | undefined;
    if (!geometry) {
      geometry = make();
      this.cache.set(key, geometry);
    }
    return geometry;
  }

  /** Whether a geometry of this name is made already. */
  keeps(key: string): boolean {
    return this.cache.has(key);
  }

  /** Whether this geometry is one of the shared ones. */
  has(geometry: THREE.BufferGeometry): boolean {
    for (const shared of this.cache.values()) if (shared === geometry) return true;
    return false;
  }

  box(w: number, h: number, d: number): THREE.BoxGeometry {
    return this.get(`box:${w}:${h}:${d}`, () => new THREE.BoxGeometry(w, h, d));
  }

  /** A box with softened edges: chairs, desks, monitors. */
  roundBox(w: number, h: number, d: number, r: number): THREE.BufferGeometry {
    return this.get(`rbox:${w}:${h}:${d}:${r}`, () => new RoundedBoxGeometry(w, h, d, 3, Math.min(r, w / 2, h / 2, d / 2)));
  }

  dispose(): void {
    for (const geometry of this.cache.values()) geometry.dispose();
    this.cache.clear();
  }
}

/** A soft round shadow drawn on a canvas, laid under things so they sit on the floor. */
export function blobTexture(): THREE.CanvasTexture {
  const canvas = document.createElement('canvas');
  canvas.width = 128;
  canvas.height = 128;
  const context = canvas.getContext('2d');
  if (context) {
    const gradient = context.createRadialGradient(64, 64, 4, 64, 64, 62);
    gradient.addColorStop(0, 'rgba(0,0,0,0.55)');
    gradient.addColorStop(0.55, 'rgba(0,0,0,0.22)');
    gradient.addColorStop(1, 'rgba(0,0,0,0)');
    context.fillStyle = gradient;
    context.fillRect(0, 0, 128, 128);
  }
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
}
