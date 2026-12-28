/*
 * After Claude Terminal's AmbientBackground.js, Copyright (C) 2026 Yanis Benyacine, under the GNU
 * General Public License version 3: see scenes/LICENSE. Rewritten for AI Bridge on 2026-12-28.
 */
import { useEffect, useRef, useState } from 'react';
import { useSceneMotion } from './sceneMotion';
import { SCENE_BRIGHTNESS, SCENE_CELL, type SceneTheme } from './sceneThemes';
import type { Scene, SceneInstance } from './scenes';

const FPS = 30;
/** Behind another program the scene only idles along. */
const UNFOCUSED_FPS = 10;
/** The moment a still picture is taken at, when everything that falls or drifts is spread out. */
export const STILL_TIME = 24;

export async function loadScene(theme: SceneTheme): Promise<Scene> {
  return (await import('./scenes')).SCENES[theme.scene];
}

/** Lets [canvas] stand for [width] × [height] CSS pixels: one canvas pixel a tile, or smooth at half size. */
export function fitScene(canvas: HTMLCanvasElement, theme: SceneTheme, width: number, height: number): void {
  const scale = theme.smooth ? 0.5 : 1 / SCENE_CELL;
  canvas.width = Math.max(1, Math.ceil(width * scale));
  canvas.height = Math.max(1, Math.ceil(height * scale));
  const ctx = canvas.getContext('2d');
  ctx?.setTransform(scale, 0, 0, scale, 0, 0);
  if (ctx) ctx.imageSmoothingEnabled = theme.smooth === true;
}

export function startScene(scene: Scene, canvas: HTMLCanvasElement, theme: SceneTheme, width: number, height: number): SceneInstance | null {
  const ctx = canvas.getContext('2d');
  return ctx && scene.create(ctx, { width, height, params: theme.params ?? {}, cell: theme.smooth ? 0 : SCENE_CELL });
}

/**
 * The live scene behind the whole window (styles/scene.css lets it through). Drawn at a sixth of
 * the window's size at most 30 times a second, slower while another program is in front, and not at
 * all while the window is hidden; one still picture when [motion] is off, or the system or
 * low-resource mode asks for less of it and the user did not choose Play anyway. A scene that fails goes,
 * and the app keeps its plain colours.
 */
export function SceneBackground({ theme, motion, lowResource }: { theme: SceneTheme; motion: boolean; lowResource: boolean }) {
  const { still } = useSceneMotion(lowResource);
  const moving = motion && !still;
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [shown, setShown] = useState(false);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    let instance: SceneInstance | null = null;
    let gone = false;
    let frame = 0;
    let time = 0;
    let last = 0;

    const fail = (error: unknown) => {
      console.warn('[scene] the live scene stopped:', error);
      cancelAnimationFrame(frame);
      frame = 0;
      instance = null;
      setShown(false);
    };
    const paint = (dt: number) => {
      try { instance?.render(moving ? time : STILL_TIME, dt); } catch (error) { fail(error); }
    };
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      if (now - last < 1000 / (document.hasFocus() ? FPS : UNFOCUSED_FPS) - 1) return;
      // A window that comes back goes on where it was: no jump.
      const dt = Math.min(0.1, (now - last) / 1000);
      last = now;
      time += dt;
      paint(dt);
    };
    const sync = () => {
      const run = moving && instance !== null && !document.hidden;
      if (run && !frame) frame = requestAnimationFrame(tick);
      if (!run) {
        cancelAnimationFrame(frame);
        frame = 0;
      }
    };
    const fit = () => fitScene(canvas, theme, window.innerWidth, window.innerHeight);
    let resizing: ReturnType<typeof setTimeout> | undefined;
    const onResize = () => {
      clearTimeout(resizing);
      resizing = setTimeout(() => {
        if (!instance) return;
        fit();
        try { instance.resize(window.innerWidth, window.innerHeight); } catch (error) { fail(error); }
        paint(0);
      }, 150);
    };

    void loadScene(theme).then((scene) => {
      if (gone) return;
      fit();
      instance = startScene(scene, canvas, theme, window.innerWidth, window.innerHeight);
      if (!instance) return;
      // Begun a little way in, so rain and snow are already on their way down.
      time = STILL_TIME;
      paint(0);
      if (instance) setShown(true);
      sync();
    }).catch(fail);
    window.addEventListener('resize', onResize);
    document.addEventListener('visibilitychange', sync);
    return () => {
      gone = true;
      clearTimeout(resizing);
      cancelAnimationFrame(frame);
      window.removeEventListener('resize', onResize);
      document.removeEventListener('visibilitychange', sync);
      try { instance?.destroy(); } catch { /* It is going anyway. */ }
    };
  }, [theme, moving]);

  // The screens let the scene through only once there is one to see.
  useEffect(() => {
    document.documentElement.classList.toggle('scene', shown);
    return () => document.documentElement.classList.remove('scene');
  }, [shown]);

  return (
    <div aria-hidden="true" data-scene={theme.id} className={`scene-layer ${shown ? '' : 'invisible'}`}>
      <canvas ref={canvasRef} className={theme.smooth ? '' : 'scene-tiles'} style={{ filter: `brightness(${SCENE_BRIGHTNESS})` }} />
    </div>
  );
}
