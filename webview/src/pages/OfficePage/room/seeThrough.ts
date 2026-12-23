import * as THREE from 'three';

/**
 * While the user walks about, whatever stands between the camera and their figure is drawn see-through,
 * so the figure is never lost behind a bookcase. The things keep their own materials; only the frame is
 * drawn with see-through copies of them.
 */

/** How much of something in the way is left to see. */
const OPACITY = 0.2;
/** Seconds between two looks at what is in the way, and how long something stays see-through after it was. */
const LOOK_EVERY = 0.12;
const STAY = 0.3;
/** How high over the floor the figure is looked for: its head, its body and its legs. */
const LOOK_AT = [1.15, 0.75, 0.35];

export class SeeThrough {
  private readonly raycaster = new THREE.Raycaster();
  private readonly ghosts = new Map<THREE.Material, THREE.Material>();
  /** What is in the way, and for how many seconds it stays see-through. */
  private readonly inTheWay = new Map<THREE.Object3D, number>();
  private wait = 0;

  /** Looks, a few times a second, for what is between `camera` and a figure that stands at `figure`. */
  look(dt: number, camera: THREE.Camera, figure: THREE.Vector3, things: () => Iterable<THREE.Object3D>): void {
    for (const [object, left] of this.inTheWay) {
      if (left <= dt || !object.parent) this.inTheWay.delete(object);
      else this.inTheWay.set(object, left - dt);
    }
    this.wait -= dt;
    if (this.wait > 0) return;
    this.wait = LOOK_EVERY;
    const from = camera.getWorldPosition(new THREE.Vector3());
    const rays = LOOK_AT.map(height => {
      const way = new THREE.Vector3(figure.x, figure.y + height, figure.z).sub(from);
      const length = way.length();
      return { ray: new THREE.Ray(from, way.divideScalar(length)), length: length - 0.25 };
    });
    const box = new THREE.Box3();
    const hit = new THREE.Vector3();
    for (const thing of things()) {
      if (!thing.visible) continue;
      box.setFromObject(thing);
      const blocks = rays.some(({ ray, length }) => {
        // First whether the ray meets the box around it: most things are nowhere near.
        if (!box.containsPoint(from)) {
          const met = ray.intersectBox(box, hit);
          if (!met || met.distanceTo(from) > length) return false;
        }
        this.raycaster.camera = camera; // sprites ask for it
        this.raycaster.ray.copy(ray);
        this.raycaster.near = 0;
        this.raycaster.far = length;
        return this.raycaster.intersectObject(thing, true).some(({ object }) => (object as THREE.Mesh).isMesh);
      });
      if (blocks) this.inTheWay.set(thing, LOOK_EVERY + STAY);
    }
  }

  /** Whether `object` is drawn see-through now. */
  has(object: THREE.Object3D): boolean {
    return this.inTheWay.has(object);
  }

  /** Draws a frame with what is in the way see-through. */
  draw(render: () => void): void {
    const own: [THREE.Mesh, THREE.Material | THREE.Material[]][] = [];
    for (const object of this.inTheWay.keys()) {
      object.traverse(child => {
        const mesh = child as THREE.Mesh;
        if (!mesh.isMesh) return;
        own.push([mesh, mesh.material]);
        mesh.material = Array.isArray(mesh.material) ? mesh.material.map(m => this.ghostOf(m)) : this.ghostOf(mesh.material);
      });
    }
    try {
      render();
    } finally {
      for (const [mesh, material] of own) mesh.material = material;
    }
  }

  /** Nothing is in the way any more. */
  clear(): void {
    this.inTheWay.clear();
    this.wait = 0;
    for (const ghost of this.ghosts.values()) ghost.dispose();
    this.ghosts.clear();
  }

  private ghostOf(material: THREE.Material): THREE.Material {
    let ghost = this.ghosts.get(material);
    if (!ghost) {
      ghost = material.clone();
      ghost.transparent = true;
      ghost.opacity = material.opacity * OPACITY;
      ghost.depthWrite = false;
      this.ghosts.set(material, ghost);
    }
    return ghost;
  }
}
