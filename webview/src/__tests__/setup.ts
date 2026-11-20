import 'reflect-metadata';
import '@testing-library/jest-dom/vitest';
import i18n, { i18nReady } from '../i18n/config';
import { resources } from '../i18n/__tests__/allCatalogs';

// The app loads catalogs on first use; tests get every locale up front so
// synchronous assertions — including labels read while a describe block is
// collected, and after a language switch — see real strings. Top-level await
// keeps this ahead of the test file's own module evaluation.
await i18nReady;
// The app starts in Turkish when no interface language is set; the tests read the English
// catalog unless they switch, as they always have.
await i18n.changeLanguage('en');
for (const [language, namespaces] of Object.entries(resources)) {
  for (const [namespace, catalog] of Object.entries(namespaces)) {
    i18n.addResourceBundle(language, namespace, catalog, true, true);
  }
}

// ---------------------------------------------------------------------------
// Hermetic browser-env guarantees (issue #193)
//
// The webview suite runs under jsdom, but a couple of browser globals are not
// dependable across the Node/jsdom versions contributors run on:
//   - `localStorage`/`sessionStorage` can be `undefined` on some Node+jsdom
//     combos. That surfaced directly as "Cannot read properties of undefined
//     (reading 'setItem')" and indirectly as theme/dir tests failing — a
//     swallowed seed write left components rendering on their defaults.
//   - jsdom never implements `matchMedia`, so any code path that reaches it
//     (e.g. SYSTEM theme resolution) throws unless a test stubs it first.
//   - jsdom never implements `ResizeObserver` either, and the chat's scroll
//     follower, its footer and the resizable panels construct one when they
//     mount. Without a stub, rendering any of them throws.
//   - jsdom has no `PointerEvent` class at all. Code that narrows an event with
//     `instanceof PointerEvent` (drag-and-drop libraries do) then throws
//     "Right-hand side of 'instanceof' is not an object" rather than simply
//     returning false, so a test dispatching pointer events crashes the run.
//
// We install deterministic implementations here so a red always means a real
// regression, regardless of the host environment. Individual tests remain free
// to re-define these (the descriptors are `configurable`/`writable`).
// ---------------------------------------------------------------------------

function createStorageMock(): Storage {
  const store = new Map<string, string>();
  return {
    get length() {
      return store.size;
    },
    clear() {
      store.clear();
    },
    getItem(key: string): string | null {
      return store.has(key) ? store.get(key)! : null;
    },
    key(index: number): string | null {
      return Array.from(store.keys())[index] ?? null;
    },
    removeItem(key: string): void {
      store.delete(key);
    },
    setItem(key: string, value: string): void {
      store.set(String(key), String(value));
    },
  } as Storage;
}

function installStorage(name: 'localStorage' | 'sessionStorage'): void {
  const mock = createStorageMock();
  Object.defineProperty(globalThis, name, { configurable: true, writable: true, value: mock });
  if (typeof window !== 'undefined') {
    Object.defineProperty(window, name, { configurable: true, writable: true, value: mock });
  }
}

installStorage('localStorage');
installStorage('sessionStorage');

if (typeof globalThis.ResizeObserver === 'undefined') {
  // Inert on purpose: nothing under test asserts on resize-driven layout, so the
  // stub only has to exist and stay silent. A version that fired callbacks would
  // invent resize events jsdom never actually produces.
  class ResizeObserverStub implements ResizeObserver {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  }
  Object.defineProperty(globalThis, 'ResizeObserver', {
    configurable: true,
    writable: true,
    value: ResizeObserverStub,
  });
}

// jsdom implements no part of the Web Animations API. A library that calls
// `getAnimations()` — on the document to settle in-flight transitions, or on an
// element before measuring it — gets an empty list, the honest answer here:
// jsdom never runs animations in the first place.
if (typeof document !== 'undefined' && typeof document.getAnimations !== 'function') {
  Object.defineProperty(document, 'getAnimations', {
    configurable: true,
    writable: true,
    value: () => [],
  });
}

if (typeof Element !== 'undefined' && typeof Element.prototype.getAnimations !== 'function') {
  Object.defineProperty(Element.prototype, 'getAnimations', {
    configurable: true,
    writable: true,
    value: () => [],
  });
}

if (typeof globalThis.IntersectionObserver === 'undefined') {
  // Same reasoning as the ResizeObserver stub: the message list builds one to
  // watch what is in view, and nothing under test depends on it firing.
  class IntersectionObserverStub implements IntersectionObserver {
    readonly root = null;
    readonly rootMargin = '';
    readonly thresholds: readonly number[] = [];
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
    takeRecords(): IntersectionObserverEntry[] {
      return [];
    }
  }
  Object.defineProperty(globalThis, 'IntersectionObserver', {
    configurable: true,
    writable: true,
    value: IntersectionObserverStub,
  });
}

if (typeof globalThis.PointerEvent === 'undefined') {
  // Extends MouseEvent so the coordinate/button fields tests rely on keep
  // working; only the pointer-specific fields are added on top.
  class PointerEventStub extends MouseEvent implements PointerEvent {
    readonly pointerId: number;
    readonly width = 1;
    readonly height = 1;
    readonly pressure: number;
    readonly tangentialPressure = 0;
    readonly tiltX = 0;
    readonly tiltY = 0;
    readonly twist = 0;
    readonly altitudeAngle = 0;
    readonly azimuthAngle = 0;
    readonly pointerType: string;
    readonly isPrimary: boolean;

    constructor(type: string, init: PointerEventInit = {}) {
      super(type, init);
      this.pointerId = init.pointerId ?? 1;
      this.pressure = init.pressure ?? (init.buttons ? 0.5 : 0);
      this.pointerType = init.pointerType ?? 'mouse';
      this.isPrimary = init.isPrimary ?? true;
    }

    getCoalescedEvents(): PointerEvent[] {
      return [];
    }

    getPredictedEvents(): PointerEvent[] {
      return [];
    }
  }
  Object.defineProperty(globalThis, 'PointerEvent', {
    configurable: true,
    writable: true,
    value: PointerEventStub,
  });
  if (typeof window !== 'undefined') {
    Object.defineProperty(window, 'PointerEvent', {
      configurable: true,
      writable: true,
      value: PointerEventStub,
    });
  }
}

// jsdom lays nothing out, so it implements no scrolling at all and
// `scrollIntoView` is simply absent. Any component that keeps a keyboard cursor
// on screen (the project picker's list does) would otherwise throw during the
// effect that follows the cursor, failing tests that never touched scrolling.
// A no-op is the honest stand-in: there is no viewport here to scroll.
if (typeof Element !== 'undefined' && typeof Element.prototype.scrollIntoView !== 'function') {
  Object.defineProperty(Element.prototype, 'scrollIntoView', {
    configurable: true,
    writable: true,
    value: () => {},
  });
}

if (typeof window !== 'undefined' && typeof window.matchMedia !== 'function') {
  const matchMediaStub = (query: string): MediaQueryList => ({
    matches: false,
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  }) as MediaQueryList;
  Object.defineProperty(window, 'matchMedia', { configurable: true, writable: true, value: matchMediaStub });
}
