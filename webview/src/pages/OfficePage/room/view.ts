import * as THREE from 'three';

/** Where the camera looks from at first: right, above and in front of the room. */
export const VIEW = new THREE.Vector3(1, 1.15, 1.25).normalize();
/** That view as angles: about the vertical (from +z toward +x) and above the floor. */
export const VIEW_AZIMUTH = Math.atan2(VIEW.x, VIEW.z);
export const VIEW_ELEVATION = Math.asin(VIEW.y);

/** The way from what the camera looks at to the camera, for an angle about the vertical and one above the floor. */
export function viewDirection(azimuth: number, elevation: number): THREE.Vector3 {
  const flat = Math.cos(elevation);
  return new THREE.Vector3(Math.sin(azimuth) * flat, Math.sin(elevation), Math.cos(azimuth) * flat);
}

/** The camera's right and up for a view along `dir` (from what it looks at toward the camera). */
export function viewBasis(dir: THREE.Vector3): { right: THREE.Vector3; up: THREE.Vector3 } {
  const right = new THREE.Vector3(0, 1, 0).cross(dir).normalize();
  const up = dir.clone().cross(right).normalize();
  return { right, up };
}

/** The angle that points the same way as `to`, the nearest to `from`: a turn to it goes the short way round. */
export function nearestAngle(from: number, to: number): number {
  return from + Math.atan2(Math.sin(to - from), Math.cos(to - from));
}

/** The least the camera may zoom in up to, and how much of the room, in metres, it may come as close as. */
const MAX_ZOOM = 3.5;
const CLOSEST_METRES = 2.3;
/** The same for a desk the camera is asked to look at. */
const FOCUS_ZOOM = 2.6;
const FOCUS_METRES = 3.6;

/**
 * How far the camera may zoom in on a view that shows `width` by `height` metres at zoom 1. Zoom 1 is
 * the whole office, so a fixed limit would keep the user further off the bigger the office is (desks,
 * a lounge, the garden at New Year): however big, one gets as close to a desk as in a small one.
 */
export function closestZoom(width: number, height: number): number {
  return Math.max(MAX_ZOOM, Math.min(width, height) / CLOSEST_METRES);
}

/** The zoom that shows one desk, however big the office is. */
export function focusZoom(width: number, height: number): number {
  return Math.max(FOCUS_ZOOM, Math.min(width, height) / FOCUS_METRES);
}

/**
 * True when a wall that faces out along `out` stands between the camera and the room for a view
 * along `view`: the camera is outside it, so it is left out and the room is seen cut open.
 */
export function wallFacesViewer(out: THREE.Vector3, view: THREE.Vector3): boolean {
  return out.dot(view) > 1e-6;
}
