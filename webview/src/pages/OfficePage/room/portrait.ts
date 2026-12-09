import * as THREE from 'three';
import { buildCharacter, type Character } from './character';
import type { Look } from './look';
import { DAY, Geometries, Materials, NIGHT } from './materials';

/**
 * A picture of one figure from the front, for the figure editor: in the room the user's own figure
 * may sit with its back to the camera. Drawn once per change of the look on a canvas of its own in
 * the page's box, with no loop, so it costs nothing while nothing changes. Disposing it lets go of
 * its WebGL context at once: the browser keeps only a few, and when there are too many it takes
 * the oldest away, which is the room's.
 */
export class Portrait {
  private readonly canvas = document.createElement('canvas');
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene = new THREE.Scene();
  private readonly camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 50);
  private readonly materials = new Materials();
  private readonly geometries = new Geometries();
  private readonly lights = new THREE.Group();
  private character: Character | null = null;
  private last: { look: Look; night: boolean } | null = null;
  private readonly resizeObserver: ResizeObserver | null;

  /**
   * Draws into a canvas it adds to `host`, filling it. A canvas of its own, never one React keeps:
   * a context lost on purpose cannot be had again from the same canvas. Throws when the computer
   * cannot draw WebGL.
   */
  constructor(host: HTMLElement) {
    const canvas = this.canvas;
    canvas.className = 'block h-full w-full';
    this.renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'low-power' });
    this.renderer.outputColorSpace = THREE.SRGBColorSpace;
    this.renderer.toneMapping = THREE.NeutralToneMapping;
    this.renderer.setClearColor(0x000000, 0);
    this.scene.add(this.lights);
    host.appendChild(canvas);
    this.resizeObserver = typeof ResizeObserver === 'function'
      ? new ResizeObserver(() => { if (this.last) this.draw(this.last.look, this.last.night); })
      : null;
    this.resizeObserver?.observe(canvas);
  }

  draw(look: Look, night: boolean): void {
    this.last = { look, night };
    const width = Math.max(1, this.canvas.clientWidth);
    const height = Math.max(1, this.canvas.clientHeight);
    this.renderer.setPixelRatio(Math.min(2, window.devicePixelRatio || 1));
    this.renderer.setSize(width, height, false);

    const palette = night ? NIGHT : DAY;
    this.lights.clear();
    this.lights.add(new THREE.HemisphereLight(palette.hemiSky, palette.hemiGround, palette.hemiIntensity + 0.5));
    this.lights.add(new THREE.AmbientLight('#ffffff', palette.ambient + 0.25));
    const key = new THREE.DirectionalLight('#ffffff', 1.1);
    key.position.set(1.5, 3, 4);
    this.lights.add(key);

    if (this.character) {
      this.character.root.removeFromParent();
      this.character.dispose();
    }
    const character = buildCharacter(look, this.materials, this.geometries, 7);
    character.setState('idle');
    // A moment of the idle pose with the eyes open, not mid-blink.
    character.update(1, 10);
    this.character = character;
    this.scene.add(character.root);

    // The head and shoulders, a little from the side and above, the top of the hair (a bun, a
    // beanie) just inside the picture.
    const half = 0.5;
    const top = new THREE.Box3().setFromObject(character.root).max.y;
    const target = new THREE.Vector3(0, top + 0.06 - half, 0.04);
    const direction = new THREE.Vector3(0.45, 0.22, 1).normalize();
    this.camera.position.copy(target).addScaledVector(direction, 10);
    this.camera.lookAt(target);
    const aspect = width / height;
    this.camera.left = -half * aspect;
    this.camera.right = half * aspect;
    this.camera.top = half;
    this.camera.bottom = -half;
    this.camera.updateProjectionMatrix();
    this.renderer.render(this.scene, this.camera);
  }

  dispose(): void {
    this.resizeObserver?.disconnect();
    this.character?.dispose();
    this.character = null;
    this.lights.clear();
    this.materials.dispose();
    this.geometries.dispose();
    this.renderer.dispose();
    this.renderer.forceContextLoss();
    this.canvas.remove();
  }
}
