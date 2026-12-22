import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  BUBBLE_BASE_MS,
  BUBBLE_FADE_MS,
  BUBBLE_MAX_MS,
  bubbleLifetime,
  Bubbles,
} from '../room/bubbles';

function bubbleOf(anchor: THREE.Object3D): HTMLElement | null {
  const object = anchor.children[0] as (THREE.Object3D & { element?: HTMLElement }) | undefined;
  return object?.element ?? null;
}

describe('bubbleLifetime', () => {
  it('is six seconds and 60 ms a character, at most fifteen', () => {
    expect(bubbleLifetime('')).toBe(BUBBLE_BASE_MS);
    expect(bubbleLifetime('hello')).toBe(6_300);
    // Characters, not UTF-16 units: an emoji is one.
    expect(bubbleLifetime('👋')).toBe(6_060);
    expect(bubbleLifetime('x'.repeat(280))).toBe(BUBBLE_MAX_MS);
  });
});

describe('Bubbles', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('shows a line over someone in the room, as text, and nobody else', () => {
    const redraw = vi.fn();
    const bubbles = new Bubbles(redraw, false);
    const ayse = new THREE.Object3D();
    bubbles.anchor('ayse', ayse);
    expect(bubbles.say('stranger', 'hi')).toBe(false);
    expect(bubbles.say('ayse', '<b>merhaba</b>')).toBe(true);
    const element = bubbleOf(ayse);
    expect(element).not.toBeNull();
    expect(element?.textContent).toBe('<b>merhaba</b>');
    expect(element?.querySelector('b')).toBeNull();
    expect(redraw).toHaveBeenCalled();
  });

  it('fades when its time is up and is gone after the fade', () => {
    const bubbles = new Bubbles(() => undefined, false);
    const ayse = new THREE.Object3D();
    bubbles.anchor('ayse', ayse);
    bubbles.say('ayse', 'hello');
    vi.advanceTimersByTime(bubbleLifetime('hello') - 1);
    expect(bubbleOf(ayse)?.classList.contains('office-bubble-leaving')).toBe(false);
    vi.advanceTimersByTime(1);
    expect(bubbleOf(ayse)?.classList.contains('office-bubble-leaving')).toBe(true);
    vi.advanceTimersByTime(BUBBLE_FADE_MS);
    expect(ayse.children).toHaveLength(0);
    expect(bubbles.size).toBe(0);
  });

  it('replaces the bubble shown with a new line and starts its time again', () => {
    const bubbles = new Bubbles(() => undefined, false);
    const ayse = new THREE.Object3D();
    bubbles.anchor('ayse', ayse);
    bubbles.say('ayse', 'first');
    vi.advanceTimersByTime(bubbleLifetime('first') + 100);
    // Fading, then a new line: it shows again, whole.
    bubbles.say('ayse', 'second');
    expect(ayse.children).toHaveLength(1);
    expect(bubbles.size).toBe(1);
    expect(bubbleOf(ayse)?.textContent).toBe('second');
    expect(bubbleOf(ayse)?.classList.contains('office-bubble-leaving')).toBe(false);
    vi.advanceTimersByTime(bubbleLifetime('second') - 1);
    expect(bubbles.size).toBe(1);
    vi.advanceTimersByTime(1 + BUBBLE_FADE_MS);
    expect(bubbles.size).toBe(0);
  });

  it('in still mode shows and hides without fading', () => {
    const redraw = vi.fn();
    const bubbles = new Bubbles(redraw, true);
    const ayse = new THREE.Object3D();
    bubbles.anchor('ayse', ayse);
    bubbles.say('ayse', 'hello');
    expect(bubbleOf(ayse)?.classList.contains('office-bubble-still')).toBe(true);
    redraw.mockClear();
    vi.advanceTimersByTime(bubbleLifetime('hello'));
    expect(ayse.children).toHaveLength(0);
    // Still mode draws only when asked, so the bubble's going asks for a frame.
    expect(redraw).toHaveBeenCalled();
  });

  it('tells who talks, once a bubble comes and once it is gone', () => {
    const said: [string, boolean][] = [];
    const bubbles: Bubbles = new Bubbles(() => undefined, false, (id, talks) => {
      expect(bubbles.talks(id)).toBe(talks);
      said.push([id, talks]);
    });
    bubbles.anchor('ayse', new THREE.Object3D());
    bubbles.say('ayse', 'hello');
    bubbles.say('ayse', 'again');
    expect(said).toEqual([['ayse', true]]);
    vi.advanceTimersByTime(bubbleLifetime('again') + BUBBLE_FADE_MS);
    expect(said).toEqual([['ayse', true], ['ayse', false]]);
    bubbles.dispose();
  });

  it('moves with a figure built again, and goes with a person who left', () => {
    const bubbles = new Bubbles(() => undefined, false);
    const before = new THREE.Object3D();
    const can = new THREE.Object3D();
    bubbles.anchor('ayse', before);
    bubbles.anchor('can', can);
    bubbles.say('ayse', 'hello');
    bubbles.say('can', 'selam');
    const after = new THREE.Object3D();
    bubbles.anchor('ayse', after);
    expect(before.children).toHaveLength(0);
    expect(bubbleOf(after)?.textContent).toBe('hello');
    bubbles.retain(['ayse']);
    expect(can.children).toHaveLength(0);
    expect(bubbles.size).toBe(1);
    expect(bubbles.say('can', 'again')).toBe(false);
    bubbles.dispose();
    expect(after.children).toHaveLength(0);
    expect(bubbles.say('ayse', 'after')).toBe(false);
  });
});
