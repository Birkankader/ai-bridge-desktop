import { describe, expect, it, vi } from 'vitest';
import en from '@/i18n/locales/en/settings.json';
import tr from '@/i18n/locales/tr/settings.json';
import { SCENES } from '../scenes';
import { readSceneSetting, SCENE_BRIGHTNESS, SCENE_CELL, SCENE_THEMES, sceneThemeOf, sceneTokens } from '../sceneThemes';

type Rgb = number[];
const rgb = (channels: string): Rgb => channels.split(' ').map(Number);
const over = (front: Rgb, back: Rgb, alpha: number): Rgb => front.map((n, i) => n * alpha + back[i] * (1 - alpha));
function luminance(color: Rgb): number {
  const [r, g, b] = color.map((n) => (n / 255 <= 0.04045 ? n / 255 / 12.92 : ((n / 255 + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a: Rgb, b: Rgb): number => {
  const [low, high] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (high + 0.05) / (low + 0.05);
};

const pixels = (width: number, height: number) => ({ width, height, data: new Uint8ClampedArray(width * height * 4) });

/** A drawing surface that takes everything and draws nothing. */
function canvasStub(): CanvasRenderingContext2D {
  const gradient = { addColorStop: () => undefined };
  const target: Record<string | symbol, unknown> = {
    createLinearGradient: () => gradient, createRadialGradient: () => gradient, createConicGradient: () => gradient,
    createImageData: pixels, getImageData: (_x: number, _y: number, w: number, h: number) => pixels(w, h),
    createPattern: () => null, measureText: () => ({ width: 10 }),
  };
  return new Proxy(target, {
    get: (all, key) => (key in all ? all[key] : () => undefined),
    set: (all, key, value) => { all[key] = value; return true; },
  }) as unknown as CanvasRenderingContext2D;
}

describe('live scenes', () => {
  it('have a scene, an id of their own and a name in both languages', () => {
    const ids = SCENE_THEMES.map((theme) => theme.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(Object.keys(en.appearance.theme.scenes)).toEqual(ids);
    expect(Object.keys(tr.appearance.theme.scenes)).toEqual(ids);
    for (const theme of SCENE_THEMES) expect(SCENES[theme.scene]).toBeDefined();
  });

  it.each(SCENE_THEMES.map((theme) => [theme.id, theme] as const))('%s keeps every text readable over the brightest thing a scene can show', (_id, theme) => {
    const tokens = sceneTokens(theme);
    const base = rgb(tokens['--surface-base-rgb']);
    const scene = over(base, [255, 255, 255].map((n) => n * SCENE_BRIGHTNESS), theme.veil);
    const page = over(base, scene, Number(tokens['--scene-page']));
    const rail = over(rgb(tokens['--surface-sunken-rgb']), scene, Number(tokens['--scene-panel']));
    for (const step of ['primary', 'secondary', 'tertiary']) {
      const text = rgb(tokens[`--text-${step}-rgb`]);
      expect(contrast(text, page)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(text, rail)).toBeGreaterThanOrEqual(4.5);
      expect(contrast(text, rgb(tokens['--surface-raised-rgb']))).toBeGreaterThanOrEqual(4.5);
    }
    const welcome = over(base, scene, Number(tokens['--scene-welcome']));
    expect(contrast(rgb(tokens['--text-primary-rgb']), welcome)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(SCENE_THEMES.map((theme) => [theme.id, theme] as const))('%s draws, goes on, takes a new size and ends without an error', (_id, theme) => {
    vi.stubGlobal('Path2D', class { rect() { /* Nothing is drawn. */ } });
    const spy = vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(canvasStub as never);
    const scene = SCENES[theme.scene].create(canvasStub(), { width: 900, height: 500, params: theme.params ?? {}, cell: theme.smooth ? 0 : SCENE_CELL });
    for (const time of [0, 24, 24.03, 90]) scene.render(time, 0.03);
    scene.resize(400, 700);
    scene.render(91, 0.03);
    scene.destroy();
    spy.mockRestore();
    vi.unstubAllGlobals();
  });

  it('fall back to the first scene and to moving for a setting this version does not know', () => {
    expect(sceneThemeOf({ id: 'from-a-newer-version' })).toBe(SCENE_THEMES[0]);
    expect(readSceneSetting(undefined)).toEqual({ id: 'neon-rain', motion: true });
    expect(readSceneSetting({ id: 'campfire', motion: false })).toEqual({ id: 'campfire', motion: false });
  });
});
