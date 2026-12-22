import * as THREE from 'three';
import type { Geometries, Materials } from './materials';
import { mesh } from './props';

/** The office's music box as it stands in the room. */
export interface Jukebox {
  /** Faces +z. */
  object: THREE.Group;
  /** Lights, record and notes at `elapsed` seconds; dim and quiet while nothing plays. */
  update(elapsed: number, playing: boolean): void;
}

const WIDTH = 0.76;
const DEPTH = 0.42;
/** Where the round top begins, and how far it reaches from its middle: 1.13 m in all, under the picture. */
const SHOULDER = 0.75;
const ARCH = WIDTH / 2;
const FRONT = DEPTH / 2;

/** What the tubes run through while a song plays, and their colour while none does. */
const TUBES = ['#ff7a59', '#ffd166', '#5ad1c8', '#8f7bff'].map(color => new THREE.Color(color));
const DIM = new THREE.Color('#8d6f56');
const NOTES = ['#ffd166', '#5ad1c8', '#ff7a59'];

function buildNote(color: string, materials: Materials, geometries: Geometries): THREE.Group {
  const note = new THREE.Group();
  const paint = materials.glow(color);
  const head = mesh(geometries.get('noteHead', () => new THREE.SphereGeometry(0.035, 12, 8)), paint, false, false);
  head.scale.set(1.2, 0.85, 0.6);
  note.add(head);
  const stem = mesh(geometries.box(0.012, 0.13, 0.012), paint, false, false);
  stem.position.set(0.034, 0.065, 0);
  note.add(stem);
  const flag = mesh(geometries.box(0.05, 0.022, 0.012), paint, false, false);
  flag.position.set(0.056, 0.115, 0);
  flag.rotation.z = -0.5;
  note.add(flag);
  return note;
}

/**
 * A music box of the old kind: a wooden case with a round top, tubes of light around the front, a record
 * behind the glass, a row of buttons and a grille. While a song plays the lights run, the record turns and
 * notes rise from it.
 */
export function buildJukebox(materials: Materials, geometries: Geometries): Jukebox {
  const object = new THREE.Group();
  const add = (geometry: THREE.BufferGeometry, material: THREE.Material, x: number, y: number, z: number, cast = false) => {
    const part = mesh(geometry, material, cast);
    part.position.set(x, y, z);
    object.add(part);
    return part;
  };
  const wood = materials.matte('#8a4b32');
  const dark = materials.matte('#3a2620');
  const metal = materials.shiny('#d9c39a');

  add(geometries.roundBox(WIDTH + 0.06, 0.1, DEPTH + 0.05, 0.03), dark, 0, 0.05, 0, true);
  add(geometries.box(WIDTH, SHOULDER - 0.08, DEPTH), wood, 0, 0.08 + (SHOULDER - 0.08) / 2, 0, true);
  const top = add(
    geometries.get('jukeboxTop', () => new THREE.CylinderGeometry(ARCH, ARCH, DEPTH, 32, 1, false, 0, Math.PI)),
    wood, 0, SHOULDER, 0, true,
  );
  // The half round lies on its back, its flat side down.
  top.rotation.set(Math.PI / 2, 0, Math.PI / 2, 'ZXY');
  // The window: a lit half round with the record standing in it.
  add(
    geometries.get('jukeboxWindow', () => new THREE.CircleGeometry(ARCH - 0.1, 32, 0, Math.PI)),
    materials.glow('#ffe3b0'), 0, SHOULDER, FRONT + 0.004,
  );
  const record = new THREE.Group();
  record.position.set(0, SHOULDER + 0.02, FRONT + 0.012);
  const disc = mesh(geometries.get('jukeboxRecord', () => new THREE.CircleGeometry(0.17, 32)), materials.matte('#20222a'), false);
  const label = mesh(geometries.get('jukeboxLabel', () => new THREE.CircleGeometry(0.06, 24)), materials.matte('#e0625c'), false);
  label.position.z = 0.002;
  // Off the middle, so the turning shows.
  const mark = mesh(geometries.box(0.03, 0.02, 0.002), materials.matte('#fff4df'), false);
  mark.position.set(0.03, 0, 0.004);
  const shine = mesh(geometries.box(0.08, 0.006, 0.002), materials.matte('#5b606d'), false);
  shine.position.set(0.115, 0, 0.002);
  record.add(disc, label, mark, shine);
  object.add(record);
  // A shelf before the lower half of the record, with the buttons on it.
  add(geometries.roundBox(WIDTH - 0.08, 0.13, 0.08, 0.02), metal, 0, SHOULDER - 0.1, FRONT + 0.02);
  for (let i = 0; i < 7; i += 1) {
    add(geometries.box(0.05, 0.035, 0.02), materials.matte(i % 2 ? '#e0625c' : '#fff4df'), -0.24 + i * 0.08, SHOULDER - 0.1, FRONT + 0.062);
  }
  // The grille.
  add(geometries.roundBox(WIDTH - 0.22, 0.38, 0.02, 0.01), dark, 0, 0.36, FRONT + 0.004);
  for (let i = 0; i < 6; i += 1) add(geometries.box(0.018, 0.34, 0.02), metal, -0.2 + i * 0.08, 0.36, FRONT + 0.014);

  // The tubes: up both sides and over the top.
  const light = materials.own(new THREE.MeshBasicMaterial({ color: DIM }));
  const inner = materials.own(new THREE.MeshBasicMaterial({ color: DIM }));
  const reach = ARCH - 0.045;
  add(geometries.get('jukeboxArch', () => new THREE.TorusGeometry(reach, 0.026, 10, 36, Math.PI)), light, 0, SHOULDER, FRONT + 0.012);
  const tube = geometries.get('jukeboxTube', () => new THREE.CylinderGeometry(0.026, 0.026, SHOULDER - 0.14, 10));
  for (const side of [-1, 1]) add(tube, inner, side * reach, 0.13 + (SHOULDER - 0.14) / 2, FRONT + 0.012);

  const notes = NOTES.map(color => buildNote(color, materials, geometries));
  for (const note of notes) {
    note.visible = false;
    object.add(note);
  }

  const paint = (material: THREE.MeshBasicMaterial, at: number) => {
    const step = ((at % TUBES.length) + TUBES.length) % TUBES.length;
    const from = Math.floor(step);
    material.color.lerpColors(TUBES[from], TUBES[(from + 1) % TUBES.length], step - from);
  };

  return {
    object,
    update(elapsed, playing) {
      if (playing) {
        paint(light, elapsed * 0.8);
        paint(inner, elapsed * 0.8 + 1.5);
        record.rotation.z = -elapsed * 3.4;
      } else {
        light.color.copy(DIM);
        inner.color.copy(DIM);
      }
      notes.forEach((note, i) => {
        note.visible = playing;
        if (!playing) return;
        const way = (elapsed * 0.3 + (i + 0.5) / notes.length) % 1;
        note.position.set((i - 1) * 0.2 + Math.sin(elapsed * 1.6 + i * 2) * 0.05, 1.16 + way * 0.7, FRONT - 0.05);
        note.rotation.z = Math.sin(elapsed * 2 + i) * 0.25;
        note.scale.setScalar(Math.max(0.001, Math.sin(way * Math.PI)));
      });
    },
  };
}
