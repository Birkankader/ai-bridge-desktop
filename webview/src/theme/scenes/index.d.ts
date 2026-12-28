/** What a scene draws with. `width` and `height` are CSS pixels; `cell` is the side of one tile, 0 for smooth. */
export interface SceneEnvironment {
  width: number;
  height: number;
  params: Readonly<Record<string, unknown>>;
  cell: number;
}

export interface SceneInstance {
  resize(width: number, height: number): void;
  /** Draws the whole frame. `time` is seconds since the start and may stand still. */
  render(time: number, dt: number): void;
  destroy(): void;
}

export interface Scene {
  id: string;
  create(ctx: CanvasRenderingContext2D, env: SceneEnvironment): SceneInstance;
}

export type SceneId =
  | 'aurora'
  | 'autumn'
  | 'bokeh'
  | 'campfire'
  | 'city'
  | 'desert'
  | 'forest'
  | 'gradient'
  | 'meadow'
  | 'neonrain'
  | 'ocean'
  | 'rain'
  | 'sakura'
  | 'snow'
  | 'space'
  | 'synthwave'
  | 'underwater'
  | 'zen';

export const SCENES: Readonly<Record<SceneId, Scene>>;
