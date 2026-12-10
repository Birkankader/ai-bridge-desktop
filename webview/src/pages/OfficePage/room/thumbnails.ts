import * as THREE from 'three';
import { buildItem, type ItemContext } from './items';
import { buildRoomItem } from './roomItems';
import { lookOf } from './look';
import { DAY, Geometries, Materials, NIGHT } from './materials';
import { buildScreens } from './props';

/**
 * Small pictures of the shop's items, the desk's and the office's, drawn once with the room's own
 * models by one offscreen renderer, then kept for the visit as image addresses. A computer that cannot
 * draw WebGL gets none, and the shop shows its items without pictures.
 */

const WIDTH = 240;
const HEIGHT = 180;
const kept = new Map<string, string>();

function key(id: string, night: boolean): string {
  return `${night ? 'n' : 'd'}:${id}`;
}

/** A picture drawn before, if any. */
export function keptThumbnail(id: string, night: boolean): string | undefined {
  return kept.get(key(id, night));
}

/**
 * Draws the pictures not drawn yet, one item a task so the page stays responsive; `onDrawn` hears
 * of each. Stops when `signal` aborts.
 */
export async function drawThumbnails(
  ids: readonly string[],
  night: boolean,
  onDrawn: (id: string, url: string) => void,
  signal: AbortSignal,
): Promise<void> {
  const missing = ids.filter(id => !kept.has(key(id, night)));
  if (missing.length === 0) return;
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true, powerPreference: 'low-power' });
  } catch {
    return;
  }
  const palette = night ? NIGHT : DAY;
  const materials = new Materials();
  const geometries = new Geometries();
  const screens = buildScreens();
  try {
    renderer.setPixelRatio(1);
    renderer.setSize(WIDTH, HEIGHT, false);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.NeutralToneMapping;
    renderer.setClearColor(0x000000, 0);
    const scene = new THREE.Scene();
    scene.add(new THREE.HemisphereLight(palette.hemiSky, palette.hemiGround, palette.hemiIntensity + 0.4));
    scene.add(new THREE.AmbientLight('#ffffff', palette.ambient + 0.2));
    const sun = new THREE.DirectionalLight(palette.sun, palette.sunIntensity);
    sun.position.set(2, 4, 3);
    scene.add(sun);
    const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 50);
    const direction = new THREE.Vector3(0.9, 0.85, 1.5).normalize();
    const ctx: ItemContext = {
      palette,
      materials,
      geometries,
      screens,
      look: lookOf('shop'),
      seed: 11,
      alone: true,
      own: material => materials.own(material),
    };
    for (const id of missing) {
      if (signal.aborted) return;
      // One item a task: the page draws in between.
      await new Promise(resolve => setTimeout(resolve, 0));
      if (signal.aborted) return;
      const deskPart = buildItem(id, ctx);
      const part = deskPart ?? buildRoomItem(id, ctx);
      if (!part) continue;
      for (const unit of deskPart?.screens ?? []) unit.mesh.material = unit.code;
      part.update?.(1.5);
      scene.add(part.object);
      const box = new THREE.Box3().setFromObject(part.object);
      const center = box.getCenter(new THREE.Vector3());
      const radius = Math.max(0.06, box.getSize(new THREE.Vector3()).length() / 2);
      camera.position.copy(center).addScaledVector(direction, 10);
      camera.lookAt(center);
      const aspect = WIDTH / HEIGHT;
      const half = radius * 1.08;
      camera.left = -half * aspect;
      camera.right = half * aspect;
      camera.top = half;
      camera.bottom = -half;
      camera.updateProjectionMatrix();
      renderer.render(scene, camera);
      const url = renderer.domElement.toDataURL('image/png');
      scene.remove(part.object);
      kept.set(key(id, night), url);
      onDrawn(id, url);
    }
  } finally {
    materials.dispose();
    geometries.dispose();
    screens.dispose();
    renderer.dispose();
    renderer.forceContextLoss();
  }
}
