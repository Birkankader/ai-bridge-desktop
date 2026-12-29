import * as THREE from 'three';
import { buildCharacter } from './character';
import { buildItem, type ItemContext } from './items';
import { buildRoomItem } from './roomItems';
import { dressed, lookOf } from './look';
import { DAY, Geometries, Materials, NIGHT } from './materials';
import { buildScreens } from './props';
import { isDress, wearSlot } from './wear';

/**
 * Small pictures of the shop's items, the desk's, the office's and the clothes, drawn once with the
 * room's own models by one offscreen renderer, then kept for the visit as image addresses. A computer
 * that cannot draw WebGL gets none, and the shop shows its items without pictures.
 */

const WIDTH = 240;
const HEIGHT = 180;
const kept = new Map<string, string>();

/**
 * A piece of clothing worn by a standing figure, and the part of the figure's height, from the top, that
 * the picture shows: the head for a hat, the legs for trousers or a skirt, all of it for a dress, the chest for the
 * rest. Null for an id that is no clothing.
 */
function wornBy(id: string, materials: Materials, geometries: Geometries): { object: THREE.Object3D; from: number; to: number } | null {
  const slot = wearSlot(id);
  if (!slot) return null;
  const dress = isDress(id);
  const figure = dress || slot === 'skirt' ? { body: 'woman', hairStyle: 'long' } : { body: 'man', hairStyle: 'short' };
  const look = dressed(lookOf('shop', { ...figure, headphones: 'off', glasses: 'none' }), { [slot]: id });
  const character = buildCharacter(look, materials, geometries, 11);
  character.setState('idle');
  character.motion.stand = 1;
  character.update(0, 10);
  const [from, to] = dress ? [0, 1] : slot === 'skirt' || slot === 'trousers' ? [0.42, 1] : [0, slot === 'hat' ? 0.3 : 0.55];
  return { object: character.root, from, to };
}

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
    // Always the light of the day, as in a shop: the room's night left clothes dark on a dark tile and
    // tinted their colours. At night only the lamps among the things are lit.
    scene.add(new THREE.HemisphereLight(DAY.hemiSky, DAY.hemiGround, DAY.hemiIntensity + 0.4));
    scene.add(new THREE.AmbientLight('#ffffff', DAY.ambient + 0.2));
    const sun = new THREE.DirectionalLight(DAY.sun, DAY.sunIntensity);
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
      const worn = part ? null : wornBy(id, materials, geometries);
      const object = part?.object ?? worn?.object;
      if (!object) continue;
      for (const unit of deskPart?.screens ?? []) unit.mesh.material = unit.code;
      part?.update?.(1.5);
      scene.add(object);
      const box = new THREE.Box3().setFromObject(object);
      // Clothes: only the part of the figure that wears them.
      if (worn) {
        const [top, height] = [box.max.y, box.max.y - box.min.y];
        box.min.y = top - height * worn.to;
        box.max.y = top - height * worn.from;
      }
      const center = box.getCenter(new THREE.Vector3());
      const radius = Math.max(0.06, box.getSize(new THREE.Vector3()).length() / 2);
      camera.position.copy(center).addScaledVector(direction, 10);
      camera.lookAt(center);
      const aspect = WIDTH / HEIGHT;
      // A figure is cut to the part that wears the thing, so it fills the picture by that part's height.
      const half = worn ? (box.max.y - box.min.y) * 0.56 : radius * 1.08;
      camera.left = -half * aspect;
      camera.right = half * aspect;
      camera.top = half;
      camera.bottom = -half;
      camera.updateProjectionMatrix();
      renderer.render(scene, camera);
      const url = renderer.domElement.toDataURL('image/png');
      scene.remove(object);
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
