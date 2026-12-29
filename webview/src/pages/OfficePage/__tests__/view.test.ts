import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import { closestZoom, focusZoom, nearestAngle, VIEW, VIEW_AZIMUTH, VIEW_ELEVATION, viewBasis, viewDirection, wallFacesViewer } from '../room/view';

describe('viewDirection', () => {
  it('gives back the first view from its angles', () => {
    const dir = viewDirection(VIEW_AZIMUTH, VIEW_ELEVATION);
    expect(dir.distanceTo(VIEW)).toBeLessThan(1e-9);
  });

  it('looks from in front (+z) at no turn and from the side at a quarter turn', () => {
    const front = viewDirection(0, Math.PI / 4);
    expect(front.x).toBeCloseTo(0);
    expect(front.z).toBeGreaterThan(0);
    const side = viewDirection(Math.PI / 2, Math.PI / 4);
    expect(side.x).toBeGreaterThan(0);
    expect(side.z).toBeCloseTo(0);
  });
});

describe('viewBasis', () => {
  it('keeps the right level and both at right angles to the view', () => {
    const dir = viewDirection(1.1, 0.7);
    const { right, up } = viewBasis(dir);
    expect(right.y).toBeCloseTo(0);
    expect(right.dot(dir)).toBeCloseTo(0);
    expect(up.dot(dir)).toBeCloseTo(0);
    expect(up.y).toBeGreaterThan(0);
    expect(right.length()).toBeCloseTo(1);
    expect(up.length()).toBeCloseTo(1);
  });
});

describe('the closest zoom', () => {
  it('comes as close to a desk in a big office as in a small one', () => {
    // At zoom 1 the view shows the whole office, in metres.
    const small = { width: 12, height: 8 };
    const big = { width: 48, height: 32 };
    const metres = ({ width, height }: typeof small, zoom: number) => Math.min(width, height) / zoom;
    expect(closestZoom(small.width, small.height)).toBeCloseTo(3.5, 1);
    expect(metres(big, closestZoom(big.width, big.height))).toBeCloseTo(metres(small, closestZoom(small.width, small.height)), 1);
    expect(metres(big, focusZoom(big.width, big.height))).toBeLessThanOrEqual(3.6);
    expect(focusZoom(big.width, big.height)).toBeLessThan(closestZoom(big.width, big.height));
  });

  it('never allows less than it did', () => {
    expect(closestZoom(4, 3)).toBe(3.5);
    expect(focusZoom(4, 3)).toBe(2.6);
  });
});

describe('nearestAngle', () => {
  it('turns the short way round', () => {
    expect(nearestAngle(0.1, Math.PI)).toBeCloseTo(Math.PI);
    expect(nearestAngle(6, 0)).toBeCloseTo(Math.PI * 2);
    expect(nearestAngle(-3, Math.PI)).toBeCloseTo(-Math.PI);
    expect(nearestAngle(0.5, 0.5)).toBeCloseTo(0.5);
  });
});

describe('wallFacesViewer', () => {
  const back = new THREE.Vector3(0, 0, -1);
  const front = new THREE.Vector3(0, 0, 1);
  const left = new THREE.Vector3(-1, 0, 0);
  const right = new THREE.Vector3(1, 0, 0);

  it('leaves out the front and right walls of the first view, as the room always was', () => {
    expect(wallFacesViewer(front, VIEW)).toBe(true);
    expect(wallFacesViewer(right, VIEW)).toBe(true);
    expect(wallFacesViewer(back, VIEW)).toBe(false);
    expect(wallFacesViewer(left, VIEW)).toBe(false);
  });

  it('shows the walls on the far side when the room is turned half round', () => {
    const turned = viewDirection(VIEW_AZIMUTH + Math.PI, VIEW_ELEVATION);
    expect(wallFacesViewer(back, turned)).toBe(true);
    expect(wallFacesViewer(left, turned)).toBe(true);
    expect(wallFacesViewer(front, turned)).toBe(false);
    expect(wallFacesViewer(right, turned)).toBe(false);
  });
});
