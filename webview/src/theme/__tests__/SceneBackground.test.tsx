import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, waitFor } from '@testing-library/react';
import { SCENES } from '../scenes';
import { SceneBackground } from '../SceneBackground';
import { setScenePlayAnyway } from '../sceneMotion';
import { sceneThemeOf } from '../sceneThemes';

const theme = sceneThemeOf({ id: 'campfire' });
const scene = { render: vi.fn(), resize: vi.fn(), destroy: vi.fn() };
let frames: FrameRequestCallback[] = [];
const through = () => document.documentElement.classList.contains('scene');
const frame = (now: number) => act(() => { const due = frames; frames = []; due.forEach((run) => run(now)); });

beforeEach(() => {
  frames = [];
  Object.values(scene).forEach((fn) => fn.mockReset());
  vi.spyOn(SCENES.campfire, 'create').mockImplementation(() => scene);
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation((() => ({ setTransform: vi.fn() })) as never);
  vi.stubGlobal('requestAnimationFrame', (run: FrameRequestCallback) => frames.push(run));
  vi.stubGlobal('cancelAnimationFrame', () => { frames = []; });
});
afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe('SceneBackground', () => {
  it('lets the scene through once it is drawn, moves it, and leaves nothing behind', async () => {
    const { unmount } = render(<SceneBackground theme={theme} motion lowResource={false} />);
    expect(through()).toBe(false);
    await waitFor(() => expect(through()).toBe(true));
    const drawn = scene.render.mock.calls.length;
    frame(10_000);
    frame(10_200);
    expect(scene.render.mock.calls.length).toBe(drawn + 2);
    unmount();
    expect(through()).toBe(false);
    expect(scene.destroy).toHaveBeenCalledOnce();
    expect(frames).toEqual([]);
  });

  it('is one still picture when it is not to move, or the system asks for less motion', async () => {
    const { unmount } = render(<SceneBackground theme={theme} motion={false} lowResource={false} />);
    await waitFor(() => expect(through()).toBe(true));
    expect(scene.render).toHaveBeenCalledOnce();
    expect(frames).toEqual([]);
    unmount();
    vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() }));
    render(<SceneBackground theme={theme} motion lowResource={false} />);
    await waitFor(() => expect(through()).toBe(true));
    expect(frames).toEqual([]);
    // Play anyway, chosen in Settings: the same window follows.
    act(() => setScenePlayAnyway(true));
    await waitFor(() => expect(frames).toHaveLength(1));
    act(() => setScenePlayAnyway(false));
    await waitFor(() => expect(frames).toEqual([]));
  });

  it('gives the plain colours back when the scene fails', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    render(<SceneBackground theme={theme} motion lowResource={false} />);
    await waitFor(() => expect(through()).toBe(true));
    scene.render.mockImplementation(() => { throw new Error('broken'); });
    frame(10_000);
    expect(through()).toBe(false);
    expect(frames).toEqual([]);
  });
});
