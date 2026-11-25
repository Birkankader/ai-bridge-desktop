import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { installTooltipLayer, TOOLTIP_DELAY_MS } from '../tooltipLayer';

let uninstall: () => void;

function pointer(type: string, target: Element, init: { pointerType?: string; relatedTarget?: Element | null } = {}) {
  const event = new MouseEvent(type, { bubbles: true, cancelable: true, relatedTarget: init.relatedTarget ?? null });
  Object.defineProperty(event, 'pointerType', { value: init.pointerType ?? 'mouse' });
  target.dispatchEvent(event);
}
const over = (target: Element, from: Element = document.body) => pointer('pointerover', target, { relatedTarget: from });
const leaveWindow = (target: Element) => pointer('pointerout', target, { relatedTarget: null });
const tip = () => document.querySelector<HTMLElement>('[data-tooltip-layer]');
const shown = () => (tip() && !tip()!.hidden ? tip()!.textContent : null);
// MutationObserver records are delivered in a microtask queued when the attribute changed.
const flush = () => new Promise<void>((resolve) => queueMicrotask(resolve));

function el(html: string): HTMLElement {
  const host = document.createElement('div');
  host.innerHTML = html;
  document.body.appendChild(host);
  return host.firstElementChild as HTMLElement;
}

beforeEach(() => {
  vi.useFakeTimers();
  document.body.innerHTML = '';
  uninstall = installTooltipLayer();
});

afterEach(() => {
  uninstall();
  vi.useRealTimers();
});

describe('tooltip layer', () => {
  it('draws a title as the theme\'s tooltip after the delay, holding the title blank while the mouse is on it', () => {
    const button = el('<button title="New chat"><svg></svg></button>');
    over(button);
    expect(button.getAttribute('title')).toBe('');
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS - 1);
    expect(shown()).toBeNull();
    vi.advanceTimersByTime(1);
    expect(shown()).toBe('New chat');
    expect(tip()).toHaveAttribute('aria-hidden', 'true');

    leaveWindow(button);
    expect(shown()).toBeNull();
    expect(button.getAttribute('title')).toBe('New chat');
  });

  it('shows the next one at once while one has just gone, as along a toolbar', () => {
    const first = el('<button title="Copy">c</button>');
    const second = el('<button title="Paste">p</button>');
    over(first);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    over(second, first);
    expect(first.getAttribute('title')).toBe('Copy');
    vi.advanceTimersByTime(0);
    expect(shown()).toBe('Paste');

    leaveWindow(second);
    vi.advanceTimersByTime(5000);
    over(first);
    vi.advanceTimersByTime(0);
    expect(shown()).toBeNull();
  });

  it('takes up a title the page writes meanwhile, and puts the newest one back', async () => {
    const button = el('<button title="Copy">c</button>');
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    button.setAttribute('title', 'Copied');
    await flush();
    expect(shown()).toBe('Copied');
    expect(button.getAttribute('title')).toBe('');

    button.setAttribute('title', 'Copy again');
    leaveWindow(button);
    expect(button.getAttribute('title')).toBe('Copy again');
  });

  it('leaves a title the page removed meanwhile removed', async () => {
    const button = el('<button title="Disabled because no model is set">Send</button>');
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    button.removeAttribute('title');
    await flush();
    expect(shown()).toBeNull();
    leaveWindow(button);
    expect(button.hasAttribute('title')).toBe(false);
  });

  it('shows a title that appears on what the mouse is already on, as the terminal\'s link hint does', async () => {
    const terminal = el('<div><canvas></canvas></div>');
    over(terminal.firstElementChild!);
    terminal.title = 'Ctrl+click to open';
    await flush();
    expect(terminal.getAttribute('title')).toBe('');
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBe('Ctrl+click to open');
  });

  it('uses the nearest title, and an empty one means none, as the web view does', () => {
    const row = el('<div title="Row"><span title="Cell">c</span><span title="">x</span><span>y</span></div>');
    const [cell, empty, plain] = Array.from(row.children);
    over(cell);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBe('Cell');
    expect(row.getAttribute('title')).toBe('Row');

    over(empty, cell);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBeNull();
    expect(cell.getAttribute('title')).toBe('Cell');

    over(plain, empty);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBe('Row');
  });

  it('goes on a press and stays away until the mouse leaves', () => {
    const button = el('<button title="Stop">s</button>');
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    pointer('pointerdown', button);
    expect(shown()).toBeNull();
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS * 4);
    expect(shown()).toBeNull();
    expect(button.getAttribute('title')).toBe('');

    leaveWindow(button);
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBe('Stop');
  });

  it('leaves a touch alone', () => {
    const button = el('<button title="New chat">n</button>');
    pointer('pointerover', button, { pointerType: 'touch' });
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(button.getAttribute('title')).toBe('New chat');
    expect(shown()).toBeNull();
  });

  it('keeps what a screen reader had while the title is blank', () => {
    const icon = el('<button title="Settings"><svg></svg></button>');
    over(icon);
    expect(icon).toHaveAttribute('aria-label', 'Settings');
    expect(icon).not.toHaveAttribute('aria-describedby');
    leaveWindow(icon);
    expect(icon).not.toHaveAttribute('aria-label');

    const named = el('<button title="Send the message (Enter)" aria-describedby="hint">Send</button>');
    over(named);
    expect(named).not.toHaveAttribute('aria-label');
    expect(named.getAttribute('aria-describedby')).toBe(`hint ${tip()!.id}`);
    expect(tip()!.textContent).toBe('Send the message (Enter)');
    leaveWindow(named);
    expect(named.getAttribute('aria-describedby')).toBe('hint');
  });

  it('shows on what Tab moves to, without touching its title, and not in a text field or after an arrow key', () => {
    const button = el('<button title="Attach a file">a</button>');
    const field = el('<input title="Search chats" />') as HTMLInputElement;
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
    button.focus();
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBe('Attach a file');
    expect(button.getAttribute('title')).toBe('Attach a file');

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
    field.focus();
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBeNull();

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
    button.focus();
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    expect(shown()).toBeNull();
  });

  it('stays through a scroll elsewhere and goes with a scroll that moves its element', () => {
    const list = el('<div><button title="Pin">p</button></div>');
    const transcript = el('<div></div>');
    over(list.firstElementChild!);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    transcript.dispatchEvent(new Event('scroll'));
    expect(shown()).toBe('Pin');
    list.dispatchEvent(new Event('scroll'));
    expect(shown()).toBeNull();
  });

  it('goes with an element that leaves the page', () => {
    const button = el('<button title="Delete">d</button>');
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    button.remove();
    vi.advanceTimersByTime(250);
    expect(shown()).toBeNull();
  });

  it('puts every title back and takes its element away when uninstalled', () => {
    const button = el('<button title="Close">x</button>');
    over(button);
    vi.advanceTimersByTime(TOOLTIP_DELAY_MS);
    uninstall();
    expect(button.getAttribute('title')).toBe('Close');
    expect(tip()).toBeNull();
    uninstall = () => {};
  });
});
