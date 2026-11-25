/**
 * The app's own tooltip for every `title` attribute.
 *
 * A `title` makes the web view draw a tooltip of its own: a box in the operating system's look
 * rather than the theme's, after a delay the page cannot set, and never on keyboard focus. The
 * app keeps writing `title` (it is what names an icon button and describes a row, for screen
 * readers and for tests), and this layer draws that text in the theme instead: one element for
 * the page, shown over what the mouse rests on, or on what Tab moves to.
 *
 * While the mouse is over an element its `title` is held blank, so the web view draws nothing,
 * and is put back when the mouse leaves. A value the page writes meanwhile (React's next
 * render, the terminal's link hint) is taken up and shown, and one the page removes stays
 * removed. While the title is blank the element keeps what it gave a screen reader: the text
 * describes it through `aria-describedby`, or names it through `aria-label` when it has no
 * text of its own.
 *
 * Text that needs more than a line of words, or a pointer that can reach into it, is the
 * `Tooltip` component's (`components/Tooltip.tsx`); both share the look and the delay.
 */

/** How long the mouse rests on an element before its tooltip shows. */
export const TOOLTIP_DELAY_MS = 500;

/** A tooltip asked for this soon after another one went away shows at once, as along a toolbar. */
const WARM_MS = 600;

/** The look of every tooltip: this layer's and the `Tooltip` component's. */
export const TOOLTIP_CLASS =
  'max-w-[28rem] whitespace-pre-wrap break-words rounded-md border border-border-default bg-surface-overlay px-2 py-1 text-label leading-snug text-text-primary shadow-lg';

const TIP_ID = 'app-tooltip';
/** Distance from the window's edges and from the element, in viewport px. */
const EDGE = 4;
const GAP = 6;
/** An element larger than this has its tooltip under the pointer, as the web view's own would. */
const ANCHOR_MAX_WIDTH = 480;
const ANCHOR_MAX_HEIGHT = 48;
const POINTER_OFFSET = 18;

const TEXT_INPUT_TYPES = new Set(['text', 'search', 'url', 'tel', 'email', 'password', 'number', '']);

/** A field the user types into: Tab into one shows no tooltip over what they are typing. */
function isTextEntry(element: Element): boolean {
  if (element instanceof HTMLTextAreaElement) return true;
  if (element instanceof HTMLInputElement) return TEXT_INPUT_TYPES.has(element.type);
  return element instanceof HTMLElement && element.isContentEditable;
}

/**
 * The element whose `title` applies at [node]: the nearest one, itself included, that has the
 * attribute. An empty `title` counts, as it does for the web view: it means no tooltip, and
 * stops an ancestor's from applying.
 */
function titledFrom(node: Element | null): Element | null {
  let element = node;
  while (element) {
    if (element.tagName === 'IFRAME') return null;
    if (element.hasAttribute('title')) return element;
    const root = element.getRootNode();
    element = element.parentElement ?? (root instanceof ShadowRoot ? root.host : null);
  }
  return null;
}

type Source = 'pointer' | 'focus';

/** Draws every `title` in [doc] as the theme's tooltip until the returned function is called. */
export function installTooltipLayer(doc: Document = document): () => void {
  const view = doc.defaultView ?? window;
  let tip: HTMLDivElement | null = null;

  // The element under the mouse whose title this layer holds blank, what it said, and whether
  // the page removed it meanwhile.
  let active: Element | null = null;
  let held = '';
  let gone = false;
  // What this layer added to [active] for a screen reader, to take away again.
  let label: string | null = null;
  let described = false;
  // Pressed, dragged or typed on: no tooltip again until the mouse leaves it.
  let quiet: Element | null = null;

  let under: Element | null = null;
  let pointer = { x: 0, y: 0 };
  let keyboard = false;

  // The element a tooltip is shown or waiting for.
  let subject: { element: Element; source: Source } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let watch: ReturnType<typeof setInterval> | undefined;
  let warmUntil = 0;

  // This layer's own `title` writes per element, so their mutation records are not taken as the page's.
  const own = new WeakMap<Element, number>();

  const write = (element: Element, value: string) => {
    own.set(element, (own.get(element) ?? 0) + 1);
    element.setAttribute('title', value);
  };

  const ensureTip = (): HTMLDivElement => {
    if (tip) return tip;
    tip = doc.createElement('div');
    tip.id = TIP_ID;
    // The element's own title (or what stands in for it while blank) is what a screen reader
    // reads; the drawn copy is left out so it is not read twice at the end of the page.
    tip.setAttribute('aria-hidden', 'true');
    tip.dataset.tooltipLayer = '';
    tip.className = `pointer-events-none fixed z-[10000] ${TOOLTIP_CLASS}`;
    tip.hidden = true;
    doc.body.appendChild(tip);
    return tip;
  };

  const textOf = (current: { element: Element; source: Source }): string =>
    current.element === active ? held : current.element.getAttribute('title') ?? '';

  const place = () => {
    if (!tip || !subject) return;
    // The document can carry CSS zoom (the UI zoom level) and the tooltip is drawn inside it,
    // so offsets are worked out in viewport px and divided back, as the context menu does.
    const zoom = parseFloat(doc.documentElement.style.zoom) || 1;
    tip.style.visibility = 'hidden';
    tip.style.left = '0px';
    tip.style.top = '0px';
    const box = tip.getBoundingClientRect();
    const rect = subject.element.getBoundingClientRect();
    const width = view.innerWidth;
    const height = view.innerHeight;
    let left: number;
    let top: number;
    if (subject.source === 'focus' || (rect.width <= ANCHOR_MAX_WIDTH && rect.height <= ANCHOR_MAX_HEIGHT)) {
      left = rect.left + rect.width / 2 - box.width / 2;
      top = rect.top - GAP - box.height;
      if (top < EDGE) top = rect.bottom + GAP;
    } else {
      left = pointer.x;
      top = pointer.y + POINTER_OFFSET;
      if (top + box.height > height - EDGE) top = pointer.y - GAP - box.height;
    }
    left = Math.max(EDGE, Math.min(left, width - box.width - EDGE));
    top = Math.max(EDGE, Math.min(top, height - box.height - EDGE));
    tip.style.left = `${left / zoom}px`;
    tip.style.top = `${top / zoom}px`;
    tip.style.visibility = '';
  };

  const hide = () => {
    clearTimeout(timer);
    timer = undefined;
    clearInterval(watch);
    watch = undefined;
    if (tip && !tip.hidden) {
      tip.hidden = true;
      warmUntil = Date.now() + WARM_MS;
    }
    subject = null;
  };

  const show = () => {
    timer = undefined;
    if (!subject) return;
    const text = textOf(subject);
    if (!text || !subject.element.isConnected) {
      hide();
      return;
    }
    const element = ensureTip();
    element.textContent = text;
    element.hidden = false;
    place();
    // A tooltip whose element went away (a row re-rendered, a dialog closed) goes with it.
    watch = setInterval(() => {
      if (!subject?.element.isConnected) hide();
    }, 250);
  };

  const want = (element: Element, source: Source) => {
    if (subject && subject.element === element && subject.source === source) {
      if (tip && !tip.hidden) {
        tip.textContent = textOf(subject);
        place();
      }
      return;
    }
    hide();
    subject = { element, source };
    timer = setTimeout(show, Date.now() < warmUntil ? 0 : TOOLTIP_DELAY_MS);
  };

  const addA11y = (element: Element) => {
    if (!held) return;
    const hasName = element.hasAttribute('aria-label') || element.hasAttribute('aria-labelledby')
      || (element.textContent ?? '').trim() !== '' || element.querySelector('img[alt]:not([alt=""])') !== null;
    if (!hasName) {
      // An icon button's title was its name.
      element.setAttribute('aria-label', held);
      label = held;
      return;
    }
    const ids = (element.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(Boolean);
    if (!ids.includes(TIP_ID)) {
      element.setAttribute('aria-describedby', [...ids, TIP_ID].join(' '));
      described = true;
    }
    ensureTip().textContent = held;
  };

  const removeA11y = (element: Element) => {
    if (label !== null && element.getAttribute('aria-label') === label) element.removeAttribute('aria-label');
    label = null;
    if (described) {
      const ids = (element.getAttribute('aria-describedby') ?? '').split(/\s+/).filter((id) => id && id !== TIP_ID);
      if (ids.length) element.setAttribute('aria-describedby', ids.join(' '));
      else element.removeAttribute('aria-describedby');
    }
    described = false;
  };

  /** The page wrote [active]'s title meanwhile: show the new text, or none. */
  const refresh = () => {
    if (!active) return;
    removeA11y(active);
    addA11y(active);
    if (!held) {
      if (subject?.element === active) hide();
      return;
    }
    if (quiet !== active) want(active, 'pointer');
  };

  const take = (records: MutationRecord[], reevaluate: boolean) => {
    let changed = false;
    let activeChanged = false;
    for (const record of records) {
      const target = record.target as Element;
      const pending = own.get(target) ?? 0;
      if (pending > 0) {
        if (pending === 1) own.delete(target);
        else own.set(target, pending - 1);
        continue;
      }
      changed = true;
      if (target === active) activeChanged = true;
    }
    if (activeChanged && active) {
      const value = active.getAttribute('title');
      if (value === null) {
        gone = true;
      } else {
        held = value;
        if (value !== '') write(active, '');
        refresh();
      }
    }
    if (changed && reevaluate) evaluate();
  };

  const observer = new MutationObserver((records) => take(records, true));

  const activate = (element: Element) => {
    active = element;
    held = element.getAttribute('title') ?? '';
    gone = false;
    if (!held) return;
    write(element, '');
    addA11y(element);
    if (quiet !== element) want(element, 'pointer');
  };

  const deactivate = () => {
    if (!active) return;
    // A title the page wrote just now is taken up first, so the newest one is what goes back.
    take(observer.takeRecords(), false);
    const element = active;
    if (subject?.source === 'pointer') hide();
    removeA11y(element);
    if (!gone && held && element.getAttribute('title') === '') write(element, held);
    if (quiet === element) quiet = null;
    active = null;
    held = '';
    gone = false;
  };

  function evaluate() {
    const next = under && under.isConnected ? titledFrom(under) : null;
    if (next === active) return;
    deactivate();
    if (next) activate(next);
  }

  const isMouse = (event: PointerEvent) => !event.pointerType || event.pointerType === 'mouse';

  const onPointerOver = (event: PointerEvent) => {
    if (!isMouse(event)) return;
    pointer = { x: event.clientX, y: event.clientY };
    under = event.target instanceof Element ? event.target : null;
    evaluate();
  };
  const onPointerMove = (event: PointerEvent) => {
    if (isMouse(event)) pointer = { x: event.clientX, y: event.clientY };
  };
  const onPointerOut = (event: PointerEvent) => {
    if (!isMouse(event) || event.relatedTarget !== null) return;
    // Out of the window: no element is under the mouse any more.
    under = null;
    evaluate();
  };
  const silence = () => {
    hide();
    if (active) quiet = active;
  };
  const onPointerDown = () => {
    keyboard = false;
    silence();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    // Only Tab shows a tooltip on what it moves to: focus that Escape hands back to a button,
    // or that arrow keys move along a list, stays as quiet as it is for the web view.
    keyboard = event.key === 'Tab';
    silence();
  };
  const onFocusIn = (event: FocusEvent) => {
    const element = event.target;
    if (!keyboard || !(element instanceof Element) || isTextEntry(element)) return;
    const text = element === active ? held : element.getAttribute('title');
    if (text) want(element, 'focus');
  };
  const onFocusOut = (event: FocusEvent) => {
    if (subject?.source === 'focus' && subject.element === event.target) hide();
  };
  // Only a scroll that moves the element goes: a transcript that follows a streaming answer
  // must not keep a composer button's tooltip from ever showing.
  const onScroll = (event: Event) => {
    const target = event.target;
    if (subject && (target === doc || (target instanceof Node && target.contains(subject.element)))) hide();
  };

  observer.observe(doc, { subtree: true, attributes: true, attributeFilter: ['title'] });
  const capture = { capture: true, passive: true } as const;
  doc.addEventListener('pointerover', onPointerOver, capture);
  doc.addEventListener('pointermove', onPointerMove, capture);
  doc.addEventListener('pointerout', onPointerOut, capture);
  doc.addEventListener('pointerdown', onPointerDown, capture);
  doc.addEventListener('keydown', onKeyDown, capture);
  doc.addEventListener('focusin', onFocusIn, capture);
  doc.addEventListener('focusout', onFocusOut, capture);
  doc.addEventListener('dragstart', silence, capture);
  doc.addEventListener('scroll', onScroll, capture);
  doc.addEventListener('wheel', hide, capture);
  doc.addEventListener('visibilitychange', hide);
  view.addEventListener('blur', hide);
  view.addEventListener('resize', hide);

  return () => {
    doc.removeEventListener('pointerover', onPointerOver, capture);
    doc.removeEventListener('pointermove', onPointerMove, capture);
    doc.removeEventListener('pointerout', onPointerOut, capture);
    doc.removeEventListener('pointerdown', onPointerDown, capture);
    doc.removeEventListener('keydown', onKeyDown, capture);
    doc.removeEventListener('focusin', onFocusIn, capture);
    doc.removeEventListener('focusout', onFocusOut, capture);
    doc.removeEventListener('dragstart', silence, capture);
    doc.removeEventListener('scroll', onScroll, capture);
    doc.removeEventListener('wheel', hide, capture);
    doc.removeEventListener('visibilitychange', hide);
    view.removeEventListener('blur', hide);
    view.removeEventListener('resize', hide);
    under = null;
    deactivate();
    hide();
    observer.disconnect();
    tip?.remove();
    tip = null;
  };
}
