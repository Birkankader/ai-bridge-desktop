import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
// `?raw`, as the app crate takes it with `include_str!`: it is not a module of this bundle.
import SCRIPT from '../preview_pick.js?raw';

type Picking = (on: boolean) => void;

/**
 * Run the script as the window does, before the page's own: `location` is ours, so what it reports
 * can be read, and `__aiBridgePreviewPick` is cleared by giving it a window object of its own.
 */
function install() {
  const location = { href: 'http://localhost:3000/page' };
  const scriptWindow = new Proxy(window, {
    get(target, key) {
      if (key === '__aiBridgePreviewPick') return Reflect.get(fresh, key);
      if (key === 'top') return scriptWindow;
      const value = Reflect.get(target, key) as unknown;
      return typeof value === 'function' ? (value as (...args: unknown[]) => unknown).bind(target) : value;
    },
    defineProperty(_, key, descriptor) {
      return Reflect.defineProperty(fresh, key, descriptor);
    },
  }) as Window & typeof globalThis;
  const fresh: { __aiBridgePreviewPick?: Picking } = {};
  new Function('window', 'location', 'document', SCRIPT)(scriptWindow, location, document);
  return { location, setPicking: fresh.__aiBridgePreviewPick as Picking };
}

function reported(location: { href: string }) {
  const url = new URL(location.href);
  return { scheme: url.protocol, host: url.host, data: JSON.parse(url.searchParams.get('d') ?? 'null') };
}

const listeners: Array<[string, EventListener, boolean]> = [];

beforeEach(() => {
  const add = window.addEventListener.bind(window);
  vi.spyOn(window, 'addEventListener').mockImplementation(((type: string, listener: EventListener, options?: boolean) => {
    listeners.push([type, listener, !!options]);
    add(type, listener, options);
  }) as typeof window.addEventListener);
  document.body.innerHTML = '<main><button id="save" type="button">Save <b>now</b></button><p>one</p><p>two</p></main>';
});

afterEach(() => {
  vi.restoreAllMocks();
  for (const [type, listener, capture] of listeners.splice(0)) window.removeEventListener(type, listener, capture);
  document.body.innerHTML = '';
  for (const element of Array.from(document.documentElement.children)) {
    if (element !== document.head && element !== document.body) element.remove();
  }
});

describe('the pick script', () => {
  it('leaves the page alone until picking is on', () => {
    const { location } = install();
    const seen = vi.fn();
    document.getElementById('save')!.addEventListener('click', seen);
    document.getElementById('save')!.click();
    expect(seen).toHaveBeenCalledOnce();
    expect(location.href).toBe('http://localhost:3000/page');
    expect(document.documentElement.children).toHaveLength(2);
  });

  it('reports a click on a private scheme, and the page never sees that click', () => {
    const { location, setPicking } = install();
    const seen = vi.fn();
    document.getElementById('save')!.addEventListener('click', seen);
    setPicking(true);
    document.getElementById('save')!.click();
    expect(seen).not.toHaveBeenCalled();
    const { scheme, host, data } = reported(location);
    expect(scheme).toBe('ai-bridge-preview:');
    expect(host).toBe('pick');
    expect(data.selector).toBe('#save');
    expect(data.html).toContain('<button id="save"');
    expect(data.url).toBe('http://localhost:3000/page');
  });

  it('picks once, then the page has its clicks back', () => {
    const { location, setPicking } = install();
    setPicking(true);
    document.getElementById('save')!.click();
    location.href = 'http://localhost:3000/page';
    const seen = vi.fn();
    document.getElementById('save')!.addEventListener('click', seen);
    document.getElementById('save')!.click();
    expect(seen).toHaveBeenCalledOnce();
    expect(location.href).toBe('http://localhost:3000/page');
  });

  it('names an element with no id by its place', () => {
    const { location, setPicking } = install();
    setPicking(true);
    document.querySelectorAll('p')[1].click();
    expect(reported(location).data.selector).toBe('body > main:nth-of-type(1) > p:nth-of-type(2)');
  });

  it('cancels on Escape without a pick', () => {
    const { location, setPicking } = install();
    setPicking(true);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(location.href).toBe('ai-bridge-preview://cancel');
  });

  it('keeps the keys from the page while picking', () => {
    const { setPicking } = install();
    const seen = vi.fn();
    document.body.addEventListener('keydown', seen);
    setPicking(true);
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true }));
    expect(seen).not.toHaveBeenCalled();
  });

  it('bounds what it sends, even half a surrogate pair at the cut', () => {
    const { location, setPicking } = install();
    document.getElementById('save')!.textContent = `${'x'.repeat(999)}😀😀\uD83D lone`;
    document.getElementById('save')!.setAttribute('title', 'y'.repeat(5000));
    setPicking(true);
    document.getElementById('save')!.click();
    const { data } = reported(location);
    expect(Array.from(data.html as string).length).toBeLessThanOrEqual(1000);
    expect(encodeURIComponent(data.html)).toBeTruthy();
  });

  it('holds off when it is in a frame', () => {
    const fresh: { __aiBridgePreviewPick?: Picking } = {};
    new Function('window', 'location', 'document', SCRIPT)({ top: {}, ...fresh }, {}, document);
    expect(listeners).toHaveLength(0);
  });

  it('highlights only while picking, under the pointer, out of the way of clicks', () => {
    const { setPicking } = install();
    document.getElementById('save')!.dispatchEvent(new MouseEvent('mousemove', { bubbles: true }));
    expect(document.documentElement.children).toHaveLength(2);
    setPicking(true);
    document.getElementById('save')!.dispatchEvent(new MouseEvent('mousemove', { bubbles: true }));
    const added = Array.from(document.documentElement.children).filter((el) => el !== document.head && el !== document.body);
    expect(added).toHaveLength(2);
    expect((added[0] as HTMLElement).style.pointerEvents).toBe('none');
    setPicking(false);
    expect(document.documentElement.children).toHaveLength(2);
  });
});
