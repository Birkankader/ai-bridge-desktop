/*
 * The colours and the scene parameters of the themes are from Claude Terminal
 * (src/renderer/ambience/themes.js), Copyright (C) 2026 Yanis Benyacine, under the GNU General
 * Public License version 3: see scenes/LICENSE. Changed for AI Bridge on 2026-12-28.
 */
import { DEFAULT_SETTINGS, SettingKey, type SettingsState } from '@/types/settings';
import { messageColorChannels } from '@/utils/messageColors';
import { paletteTokens } from './customTheme';
import type { SceneId } from './scenes';

export type SceneThemeSetting = SettingsState[SettingKey.SCENE_THEME];

/** A live scene as a theme: what moves behind the window, and the colours of the app over it. */
export interface SceneTheme {
  id: string;
  scene: SceneId;
  params?: Readonly<Record<string, unknown>>;
  /** Drawn smooth. The others are drawn in tiles of {@link SCENE_CELL} pixels. */
  smooth?: true;
  palette: { background: string; raised: string; text: string; accent: string };
  /** How much of the background colour lies over the whole scene, 0 to 1. */
  veil: number;
  /** How much more lies under the rail and the bars, 0 to 1. The page people read on gets {@link PAGE_EXTRA} on top. */
  panel: number;
}

/** The side of one tile of a scene, in CSS pixels. */
export const SCENE_CELL = 6;
/** How bright the scene itself is drawn, so white snow is no lamp behind the text. */
export const SCENE_BRIGHTNESS = 0.7;
/** What lies under the text of a page beside {@link SceneTheme.panel}. */
export const PAGE_EXTRA = 0.1;
/** How much of a page's layer a chat that has not begun keeps: there is little to read yet. */
export const WELCOME_SHARE = 0.55;

// The names are in the settings catalog, `appearance.theme.scenes.<id>`.
export const SCENE_THEMES: readonly SceneTheme[] = [
  {
    id: 'neon-rain', scene: 'neonrain',
    palette: { background: '#0b0a1d', raised: '#15132b', text: '#ece8ff', accent: '#ff6fa8' },
    veil: 0.2, panel: 0.6,
  },
  {
    id: 'midnight-ocean', scene: 'ocean',
    palette: { background: '#070b1d', raised: '#0f1630', text: '#e4e9ff', accent: '#8ab4ff' },
    veil: 0.38, panel: 0.58,
  },
  {
    id: 'aurora-borealis', scene: 'aurora',
    palette: { background: '#061019', raised: '#0c1c26', text: '#e2fbf3', accent: '#5ef2b4' },
    veil: 0.36, panel: 0.56,
  },
  {
    id: 'moonlit-forest', scene: 'forest',
    palette: { background: '#0d1024', raised: '#161a33', text: '#ecebf7', accent: '#ffd27a' },
    veil: 0.4, panel: 0.6,
  },
  {
    id: 'starry-meadow', scene: 'meadow',
    palette: { background: '#0a0e26', raised: '#121836', text: '#e9e8ff', accent: '#d6e87a' },
    veil: 0.36, panel: 0.58,
  },
  {
    id: 'desert-night', scene: 'desert',
    palette: { background: '#0d0b22', raised: '#171331', text: '#f1e9f5', accent: '#e8a0b4' },
    veil: 0.4, panel: 0.6,
  },
  {
    id: 'deep-space', scene: 'space',
    palette: { background: '#07071a', raised: '#10112b', text: '#eceeff', accent: '#a78bfa' },
    veil: 0.34, panel: 0.56,
  },
  {
    id: 'lagoon', scene: 'ocean',
    palette: { background: '#06222b', raised: '#0b303b', text: '#e3f7f8', accent: '#2dd4bf' },
    veil: 0.52, panel: 0.62,
    params: {
      skyTop: '#2b7bb9', skyBottom: '#9fd8e8', waterTop: '#3aa6b9', waterBottom: '#0b4a63',
      moonColor: '#fff6d8', islandColor: '#1d5a52', stars: 0, horizon: 0.5,
    },
  },
  {
    id: 'misty-morning', scene: 'forest',
    palette: { background: '#121a24', raised: '#1b2633', text: '#eef2f7', accent: '#9cc3e6' },
    veil: 0.55, panel: 0.64,
    params: {
      skyTop: '#8fa6c4', skyBottom: '#dfe3ea', moonColor: '#fff8e7', treeFar: '#93a3b8',
      treeNear: '#2c3a4a', fogColor: '#eef1f5', fireflyColor: '#fff6d0', fireflies: 0, stars: 0,
      moon: false, rays: true, fog: 0.8,
    },
  },
  {
    id: 'autumn-gold', scene: 'autumn',
    palette: { background: '#1a1018', raised: '#261824', text: '#fbeee6', accent: '#f0a04b' },
    veil: 0.48, panel: 0.62,
  },
  {
    id: 'dawn-meadow', scene: 'meadow',
    palette: { background: '#171833', raised: '#222447', text: '#f4ecff', accent: '#ffb39a' },
    veil: 0.5, panel: 0.62,
    params: {
      skyTop: '#5d6aa8', skyBottom: '#f0b9a6', horizonGlow: '#ffd3a8', milkyColor: '#ffffff',
      hillFar: '#7c79a8', hillNear: '#4d4a7a', grassColor: '#2a2a4a', grassTip: '#9a94c4',
      fireflyColor: '#fff0b0', stars: 0.15, fireflies: 0.2, milkyWay: false,
    },
  },
  {
    id: 'golden-dunes', scene: 'desert',
    palette: { background: '#1d130c', raised: '#2a1c12', text: '#fbefe1', accent: '#f2b35a' },
    veil: 0.55, panel: 0.64,
    params: {
      skyTop: '#5b7fbf', skyBottom: '#f3c98b', horizonColor: '#f6b37a', orbColor: '#fff1c9',
      duneLight: '#e8b06a', duneShadow: '#9a5a34', caravanColor: '#5a3420', stars: 0,
    },
  },
  {
    id: 'snowy-day', scene: 'snow',
    palette: { background: '#101a2a', raised: '#18263a', text: '#f2f6fd', accent: '#7cc4ff' },
    veil: 0.56, panel: 0.64,
    params: {
      skyTop: '#7fa6d6', skyBottom: '#e6eef8', mountainColor: '#9fb3d1', treeColor: '#2f4a5e',
      snowColor: '#ffffff', windowColor: '#ffd28a', density: 0.5,
    },
  },
  {
    id: 'deep-sea', scene: 'underwater',
    palette: { background: '#041422', raised: '#082033', text: '#def6ff', accent: '#5ee0f0' },
    veil: 0.42, panel: 0.6,
  },
  {
    id: 'rainy-window', scene: 'rain',
    palette: { background: '#0f1024', raised: '#191a36', text: '#eceaff', accent: '#ffaa66' },
    veil: 0.38, panel: 0.58,
  },
  {
    id: 'tokyo-rain', scene: 'rain',
    palette: { background: '#0d0a1f', raised: '#171230', text: '#f3eaff', accent: '#ff4fa0' },
    veil: 0.4, panel: 0.58,
    params: {
      bgTop: '#140f2a', bgBottom: '#2a1036', bokeh1: '#ff4fa0', bokeh2: '#3fd6ff', bokeh3: '#b46bff',
      rainColor: '#d6c8ff', rainDensity: 0.75, wind: 0.2,
    },
  },
  {
    id: 'snowy-cabin', scene: 'snow',
    palette: { background: '#0f1428', raised: '#181f3a', text: '#eef0fb', accent: '#ffbe6e' },
    veil: 0.42, panel: 0.6,
  },
  {
    id: 'campfire', scene: 'campfire',
    palette: { background: '#120c0a', raised: '#1e1512', text: '#f8ece2', accent: '#ff9a4a' },
    veil: 0.34, panel: 0.58,
  },
  {
    id: 'lofi-city', scene: 'city',
    palette: { background: '#0e0f24', raised: '#181a36', text: '#efeaff', accent: '#ffc982' },
    veil: 0.38, panel: 0.58,
  },
  {
    id: 'cafe-dusk', scene: 'city',
    palette: { background: '#17111f', raised: '#231a2e', text: '#fbeee8', accent: '#ffb27a' },
    veil: 0.44, panel: 0.6,
    params: {
      skyTop: '#2b2350', skyBottom: '#c4796f', horizonGlow: '#ffb27a', farColor: '#5a4170',
      midColor: '#3a2a52', nearColor: '#1c1530', windowColor: '#ffd08a', windows: 0.5, moon: false,
    },
  },
  {
    id: 'sakura-dusk', scene: 'sakura',
    palette: { background: '#1a1224', raised: '#261a33', text: '#fdeef6', accent: '#f5b3c8' },
    veil: 0.46, panel: 0.62,
  },
  {
    id: 'dream-bokeh', scene: 'bokeh',
    palette: { background: '#120f22', raised: '#1d1830', text: '#f5ecf8', accent: '#e58fa8' },
    veil: 0.32, panel: 0.56,
  },
  {
    id: 'koi-pond', scene: 'zen',
    palette: { background: '#0c1520', raised: '#132030', text: '#e8f0f5', accent: '#e3804f' },
    veil: 0.3, panel: 0.56,
  },
  {
    id: 'nebula-dream', scene: 'space',
    palette: { background: '#110a22', raised: '#1b1233', text: '#f7ecff', accent: '#ff8fb1' },
    veil: 0.36, panel: 0.56,
    params: {
      background: '#120a24', nebulaA: '#c26bd8', nebulaB: '#ff8fb1', nebulaC: '#6a7cff', planet: false,
      nebula: 1.3,
    },
  },
  {
    id: 'synthwave', scene: 'synthwave',
    palette: { background: '#110c26', raised: '#1c1438', text: '#fbeaff', accent: '#f0648e' },
    veil: 0.44, panel: 0.6,
  },
  {
    id: 'outrun-teal', scene: 'synthwave',
    palette: { background: '#04131c', raised: '#0a2230', text: '#e2fffa', accent: '#2ee6c8' },
    veil: 0.44, panel: 0.6,
    params: {
      skyTop: '#061826', skyMid: '#0f3b4f', skyBottom: '#1f7a7a', sunTop: '#d8fff4', sunBottom: '#2ee6c8',
      gridColor: '#2ee6c8', mountainColor: '#06202c', groundColor: '#041019',
    },
  },
  {
    id: 'vaporwave', scene: 'synthwave',
    palette: { background: '#18122e', raised: '#241b42', text: '#fff0fb', accent: '#9ef0ff' },
    veil: 0.48, panel: 0.62,
    params: {
      skyTop: '#2a1f4f', skyMid: '#6a4b8f', skyBottom: '#f29bc1', sunTop: '#fff2b0', sunBottom: '#ff9ad5',
      gridColor: '#9ef0ff', mountainColor: '#3a2a66', groundColor: '#22183f',
    },
  },
  {
    id: 'velvet', scene: 'gradient', smooth: true,
    palette: { background: '#0e0d1d', raised: '#18162e', text: '#efeaff', accent: '#c58bd6' },
    veil: 0.28, panel: 0.55,
  },
  {
    id: 'matcha', scene: 'gradient', smooth: true,
    palette: { background: '#0c140f', raised: '#142019', text: '#eef5ea', accent: '#a3c86c' },
    veil: 0.3, panel: 0.55,
    params: { baseColor: '#0f1a14', blob1: '#3f7a52', blob2: '#a3b86c', blob3: '#2c5a5a', blob4: '#d8c88a' },
  },
  {
    id: 'ink', scene: 'gradient', smooth: true,
    palette: { background: '#0a0a0e', raised: '#141419', text: '#e6e6ea', accent: '#cfd3dc' },
    veil: 0.2, panel: 0.6,
    params: {
      baseColor: '#0b0b0f', blob1: '#26263a', blob2: '#3a2f45', blob3: '#1f3340', blob4: '#40362c',
      grain: 0.5,
    },
  },
  {
    id: 'zen-sand', scene: 'zen', smooth: true,
    palette: { background: '#15130f', raised: '#211e18', text: '#f5efe3', accent: '#c9a86a' },
    veil: 0.55, panel: 0.62,
    params: { sand: true, waterColor: '#b8a888', rippleColor: '#e8dcc0', lilyColor: '#5b5348' },
  },
];

/** The chosen scene; the first one for an id this version does not know. */
export function sceneThemeOf(setting?: Partial<SceneThemeSetting> | null): SceneTheme {
  return SCENE_THEMES.find((theme) => theme.id === setting?.id) ?? SCENE_THEMES[0];
}

export function readSceneSetting(setting?: Partial<SceneThemeSetting> | null): SceneThemeSetting {
  return {
    id: sceneThemeOf(setting ?? DEFAULT_SETTINGS[SettingKey.SCENE_THEME]).id,
    motion: setting?.motion !== false,
  };
}

function blend(front: string, back: string, amount: number): string {
  const [a, b] = [front, back].map((hex) => messageColorChannels(hex).split(' ').map(Number));
  return a.map((n, i) => Math.round(b[i] + (n - b[i]) * amount)).join(' ');
}

/** The scene's colours as the tokens every screen is drawn with, and how thick each layer over it is. */
export function sceneTokens({ palette, veil, panel }: SceneTheme): Record<string, string> {
  const { background, raised, text, accent } = palette;
  return {
    ...paletteTokens({ background, accent }),
    '--surface-raised-rgb': messageColorChannels(raised),
    '--surface-overlay-rgb': blend(text, raised, 0.04),
    '--surface-hover-rgb': blend(text, raised, 0.09),
    '--surface-pressed-rgb': blend(text, raised, 0.14),
    '--text-primary-rgb': messageColorChannels(text),
    '--text-secondary-rgb': blend(text, background, 0.84),
    '--text-tertiary-rgb': blend(text, background, 0.74),
    '--scene-veil': String(veil),
    '--scene-panel': String(panel),
    '--scene-page': (panel + PAGE_EXTRA).toFixed(2),
    '--scene-welcome': ((panel + PAGE_EXTRA) * WELCOME_SHARE).toFixed(2),
  };
}
