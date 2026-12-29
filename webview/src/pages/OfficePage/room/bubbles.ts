import { isEmojiOnly } from '../emojis';
import type * as THREE from 'three';
import { CSS2DObject } from 'three/examples/jsm/renderers/CSS2DRenderer.js';
import './bubbles.css';

/**
 * Speech bubbles over the figures in the office room: what someone said in the office's chat,
 * shown for a few seconds and then gone. One bubble a person; a new line replaces the one shown
 * and starts its time again, so a bubble never covers the people beside it.
 *
 * A bubble hangs from the figure's `labelAnchor`, above the name tag, so it goes where the figure
 * goes and moves to a new figure when the scene builds one. Its text is set with `textContent`,
 * never as markup.
 */

/** How long a bubble stays before it fades: 6 seconds and 60 ms a character, at most 15 seconds. */
export const BUBBLE_BASE_MS = 6_000;
export const BUBBLE_PER_CHAR_MS = 60;
export const BUBBLE_MAX_MS = 15_000;
/** How long the fade takes; in still mode a bubble goes at once. Matches `bubbles.css`. */
export const BUBBLE_FADE_MS = 400;

/** How long a bubble with `text` is shown before it fades. */
export function bubbleLifetime(text: string): number {
  return Math.min(BUBBLE_MAX_MS, BUBBLE_BASE_MS + BUBBLE_PER_CHAR_MS * Array.from(text).length);
}

interface Shown {
  object: CSS2DObject;
  element: HTMLDivElement;
  text: HTMLSpanElement;
  /** Ends the bubble's time, or its fade. */
  timer?: ReturnType<typeof setTimeout>;
}

export class Bubbles {
  private readonly anchors = new Map<string, THREE.Object3D>();
  private readonly shown = new Map<string, Shown>();
  private still: boolean;
  private disposed = false;

  /**
   * `redraw` asks the scene for a frame, so a bubble shows and goes in still mode too. `onTalk` is told
   * when a person's bubble comes and goes, so their name shows with their words.
   */
  constructor(
    private readonly redraw: () => void,
    still: boolean,
    private readonly onTalk: (id: string, talks: boolean) => void = () => undefined,
  ) {
    this.still = still;
  }

  /** Where `id`'s bubble hangs: the figure's label anchor. A bubble shown moves to it. */
  anchor(id: string, anchor: THREE.Object3D): void {
    if (this.disposed) return;
    this.anchors.set(id, anchor);
    const shown = this.shown.get(id);
    if (shown && shown.object.parent !== anchor) {
      anchor.add(shown.object);
      this.redraw();
    }
  }

  /** Only these people are in the room now: the others' bubbles go at once. */
  retain(ids: Iterable<string>): void {
    const keep = new Set(ids);
    for (const id of [...this.anchors.keys()]) {
      if (keep.has(id)) continue;
      this.anchors.delete(id);
      this.remove(id);
    }
  }

  /** Shows `text` over `id`'s figure; false when they are not in the room. */
  say(id: string, text: string): boolean {
    if (this.disposed) return false;
    const anchor = this.anchors.get(id);
    if (!anchor) return false;
    let shown = this.shown.get(id);
    if (shown) {
      clearTimeout(shown.timer);
      shown.element.classList.remove('office-bubble-leaving');
    } else {
      const element = document.createElement('div');
      element.className = 'office-bubble';
      const bubble = document.createElement('span');
      bubble.className = 'office-bubble-text';
      element.append(bubble);
      const object = new CSS2DObject(element);
      // The bottom middle of the bubble at the anchor; the CSS lifts it over the name tag.
      object.center.set(0.5, 1);
      shown = { object, element, text: bubble };
      this.shown.set(id, shown);
      this.onTalk(id, true);
    }
    shown.text.textContent = text;
    shown.text.classList.toggle('office-bubble-emoji', isEmojiOnly(text));
    shown.element.classList.toggle('office-bubble-still', this.still);
    if (shown.object.parent !== anchor) anchor.add(shown.object);
    const current = shown;
    current.timer = setTimeout(() => this.leave(id, current), bubbleLifetime(text));
    this.redraw();
    return true;
  }

  /** Still mode shows and hides a bubble without fading it. */
  setStill(still: boolean): void {
    this.still = still;
    for (const shown of this.shown.values()) shown.element.classList.toggle('office-bubble-still', still);
  }

  /** Whether `id`'s bubble is shown. */
  talks(id: string): boolean {
    return this.shown.has(id);
  }

  /** How many bubbles are shown (for tests). */
  get size(): number {
    return this.shown.size;
  }

  dispose(): void {
    this.disposed = true;
    for (const id of [...this.shown.keys()]) this.remove(id);
    this.anchors.clear();
  }

  private leave(id: string, shown: Shown): void {
    if (this.shown.get(id) !== shown) return;
    if (this.still) {
      this.remove(id);
      return;
    }
    shown.element.classList.add('office-bubble-leaving');
    shown.timer = setTimeout(() => this.remove(id), BUBBLE_FADE_MS);
  }

  private remove(id: string): void {
    const shown = this.shown.get(id);
    if (!shown) return;
    clearTimeout(shown.timer);
    this.shown.delete(id);
    this.onTalk(id, false);
    // Taking it out of the scene takes its element out of the page too.
    shown.object.removeFromParent();
    shown.element.remove();
    if (!this.disposed) this.redraw();
  }
}
