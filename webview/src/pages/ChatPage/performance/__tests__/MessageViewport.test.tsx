import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MessageViewport } from '../MessageViewport';
import { PANEL_VISIBILITY_EVENT } from '../usePageActivity';
import { setChatFindOpen } from '../../find/chatFindState';

const viewport = vi.hoisted(() => ({
  listener: (_visible: boolean) => {},
  listeners: new Set<(visible: boolean) => void>(),
  stop: vi.fn(),
}));
vi.mock('../observeMessageViewport', () => ({
  observeMessageViewport: (_element: HTMLElement, listener: (visible: boolean) => void) => {
    viewport.listener = listener;
    viewport.listeners.add(listener);
    return () => {
      viewport.listeners.delete(listener);
      viewport.stop();
    };
  },
}));

let observers: { callback: ResizeObserverCallback; connected: boolean }[] = [];
let hidden = false;
const native = window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean };
/** Every connected observer reports the block size its message was laid out at. */
const measureAll = (blockSize: number) => observers.filter(o => o.connected).forEach(o =>
  o.callback([{ borderBoxSize: [{ blockSize }] } as unknown as ResizeObserverEntry], {} as ResizeObserver));

beforeEach(() => {
  hidden = false;
  observers = [];
  delete native.__AI_BRIDGE_PANEL_VISIBLE__;
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden);
  vi.stubGlobal('ResizeObserver', class {
    private entry: { callback: ResizeObserverCallback; connected: boolean };
    constructor(callback: ResizeObserverCallback) {
      this.entry = { callback, connected: true };
      observers.push(this.entry);
    }
    observe() {}
    disconnect() { this.entry.connected = false; }
  });
});
afterEach(() => {
  cleanup();
  delete native.__AI_BRIDGE_PANEL_VISIBLE__;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('MessageViewport', () => {
  it('reclaims completed inert DOM only after measurement and preserves the prepend/scroll anchor', () => {
    const view = render(<div data-chat-scroll><MessageViewport messageUuid="old" enabled reclaim><span>old answer</span></MessageViewport></div>);
    const scroll = view.container.firstElementChild as HTMLElement;
    scroll.scrollTop = 900;
    act(() => viewport.listener(false));
    expect(screen.getByText('old answer')).toBeInTheDocument();
    act(() => measureAll(480));
    const row = view.container.querySelector<HTMLElement>('[data-message-uuid="old"]')!;
    expect(screen.queryByText('old answer')).toBeNull();
    expect(row.style.height).toBe('480px');
    expect(row.dataset.messageWindowed).toBe('true');
    expect(scroll.scrollTop).toBe(900);
    // Application search focuses the stable wrapper before its final scroll.
    fireEvent.focus(row);
    expect(screen.getByText('old answer')).toBeInTheDocument();
    expect(row.style.height).toBe('');
    expect(scroll.scrollTop).toBe(900);
  });

  it('retains an interacted card and restores absent text while a range is selected', () => {
    const view = render(<MessageViewport enabled reclaim><span>selectable answer</span><input aria-label="draft" defaultValue="draft" /></MessageViewport>);
    const input = screen.getByRole('textbox');
    fireEvent.pointerDown(input);
    fireEvent.change(input, { target: { value: 'kept' } });
    act(() => measureAll(120));
    act(() => viewport.listener(false));
    expect(screen.getByRole('textbox')).toBe(input);
    expect(input).toHaveValue('kept');
    view.unmount();

    render(<><span>selection source</span><MessageViewport enabled reclaim><span>restored for copy</span></MessageViewport></>);
    act(() => measureAll(120));
    act(() => viewport.listener(false));
    expect(screen.queryByText('restored for copy')).toBeNull();
    const range = document.createRange();
    range.selectNodeContents(screen.getByText('selection source'));
    act(() => { document.getSelection()!.addRange(range); document.dispatchEvent(new Event('selectionchange')); });
    expect(screen.getByText('restored for copy')).toBeInTheDocument();
    act(() => { document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); });
    expect(screen.queryByText('restored for copy')).toBeNull();
  });

  it('invalidates old heights and remounts for layout measurement after width changes', () => {
    const view = render(<div data-chat-scroll><MessageViewport enabled reclaim><span>wrapped answer</span></MessageViewport></div>);
    act(() => measureAll(300));
    act(() => viewport.listener(false));
    expect(screen.queryByText('wrapped answer')).toBeNull();
    act(() => observers.filter(o => o.connected).forEach(o => o.callback([
      { contentRect: { width: 320 } } as unknown as ResizeObserverEntry,
    ], {} as ResizeObserver)));
    expect(screen.getByText('wrapped answer')).toBeInTheDocument();
    expect(view.container.querySelector('[data-message-windowed]')).toBeNull();
  });

  it('skips heavy prop renders offscreen, retains DOM/local draft, and wakes to the newest content', () => {
    const heavy = vi.fn(({ text }: { text: string }) => <><span>{text}</span><input defaultValue="draft" /></>);
    const Heavy = heavy;
    const view = render(<MessageViewport messageUuid="m" enabled><Heavy text="initial" /></MessageViewport>);
    const input = screen.getByRole('textbox');
    fireEvent.change(input, { target: { value: 'unsent draft' } });
    act(() => viewport.listener(false));
    const count = heavy.mock.calls.length;
    view.rerender(<MessageViewport messageUuid="m" enabled><Heavy text="intermediate" /></MessageViewport>);
    view.rerender(<MessageViewport messageUuid="m" enabled><Heavy text="latest" /></MessageViewport>);
    expect(heavy).toHaveBeenCalledTimes(count);
    expect(screen.getByText('initial')).toBeInTheDocument();
    expect(screen.getByRole('textbox')).toBe(input);
    expect(input).toHaveValue('unsent draft');
    act(() => viewport.listener(true));
    expect(screen.getByText('latest')).toBeInTheDocument();
    expect(screen.getByRole('textbox')).toBe(input);
    expect(input).toHaveValue('unsent draft');
  });

  it('suspends on real native tab hiding even when document.hidden stays false', () => {
    const view = render(<MessageViewport enabled><span>old</span></MessageViewport>);
    act(() => {
      native.__AI_BRIDGE_PANEL_VISIBLE__ = false;
      window.dispatchEvent(new Event(PANEL_VISIBILITY_EVENT));
    });
    view.rerender(<MessageViewport enabled><span>arrived in background</span></MessageViewport>);
    expect(screen.queryByText('arrived in background')).toBeNull();
    act(() => {
      native.__AI_BRIDGE_PANEL_VISIBLE__ = true;
      window.dispatchEvent(new Event(PANEL_VISIBILITY_EVENT));
    });
    expect(screen.getByText('arrived in background')).toBeInTheDocument();
  });

  it('uses measured intrinsic height without writing the scroll offset', () => {
    const view = render(<div data-chat-scroll><MessageViewport messageUuid="m" enabled><span>text</span></MessageViewport></div>);
    const scroll = view.container.firstElementChild as HTMLElement;
    scroll.scrollTop = 740;
    act(() => measureAll(360));
    act(() => viewport.listener(false));
    const message = view.container.querySelector<HTMLElement>('[data-message-uuid]')!;
    expect(message.style.containIntrinsicBlockSize).toBe('auto 360px');
    expect(scroll.scrollTop).toBe(740);
    act(() => viewport.listener(true));
    expect(scroll.scrollTop).toBe(740);
  });

  it('lays a fresh message out in full until its real height is known, even when it starts off screen', () => {
    // A skipped message with no remembered size is 0px tall. Skipping before the
    // first measurement collapsed a newly loaded page, and every scroll position
    // computed in that window — prepend anchor, auto-follow — landed elsewhere.
    render(<MessageViewport messageUuid="m" enabled><span>older reply</span></MessageViewport>);
    const message = document.querySelector<HTMLElement>('[data-message-uuid="m"]')!;
    act(() => viewport.listener(false));
    expect(message.style.contentVisibility).toBe('');
    expect(message.style.containIntrinsicBlockSize).toBe('');

    act(() => measureAll(480));
    expect(message.style.contentVisibility).toBe('auto');
    expect(message.style.containIntrinsicBlockSize).toBe('auto 480px');
    // Measured and far away: nothing keeps observing it.
    expect(observers.filter(o => o.connected)).toHaveLength(0);
  });

  it('wakes only the messages a selection reaches into, so the rest keep their layout', () => {
    render(<>
      <MessageViewport messageUuid="selected" enabled><span>picked text</span></MessageViewport>
      <MessageViewport messageUuid="other" enabled><span>untouched</span></MessageViewport>
    </>);
    const message = (uuid: string) => document.querySelector<HTMLElement>(`[data-message-uuid="${uuid}"]`)!;
    act(() => measureAll(120));
    act(() => viewport.listeners.forEach(listener => listener(false)));
    expect(message('selected').style.contentVisibility).toBe('auto');

    const range = document.createRange();
    range.selectNodeContents(screen.getByText('picked text'));
    act(() => {
      document.getSelection()!.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
    });
    expect(message('selected').style.contentVisibility).toBe('');
    expect(message('other').style.contentVisibility).toBe('auto');

    act(() => {
      document.getSelection()!.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
    });
    expect(message('selected').style.contentVisibility).toBe('auto');
  });

  it('keeps focused controls current and resumes normal rendering when mode is disabled', () => {
    const view = render(<MessageViewport enabled><input aria-label="field" defaultValue="before" /></MessageViewport>);
    act(() => viewport.listener(false));
    fireEvent.focus(screen.getByRole('textbox'));
    view.rerender(<MessageViewport enabled><input aria-label="new field" defaultValue="after" /></MessageViewport>);
    expect(screen.getByLabelText('new field')).toBeInTheDocument();
    fireEvent.blur(screen.getByRole('textbox'));
    view.rerender(<MessageViewport enabled={false}><span>mode disabled</span></MessageViewport>);
    expect(screen.getByText('mode disabled')).toBeInTheDocument();
  });

  describe('skipping distant rows of a long chat outside low resource mode', () => {
    const row = () => document.querySelector<HTMLElement>('[data-message-uuid="m"]')!;

    it('skips layout and paint of a far row but keeps it mounted and current', () => {
      const view = render(<MessageViewport messageUuid="m" enabled={false} skipDistant><span>first</span></MessageViewport>);
      act(() => measureAll(240));
      act(() => viewport.listener(false));
      expect(row().style.contentVisibility).toBe('auto');
      expect(row().style.containIntrinsicBlockSize).toBe('auto 240px');
      // A streaming reply or a new result still reaches it: only low resource mode freezes.
      view.rerender(<MessageViewport messageUuid="m" enabled={false} skipDistant><span>latest</span></MessageViewport>);
      expect(screen.getByText('latest')).toBeInTheDocument();
      expect(row().dataset.messageWindowed).toBeUndefined();
    });

    it('never skips a row near the viewport, where paint containment would clip its menus and shadows', () => {
      render(<MessageViewport messageUuid="m" enabled={false} skipDistant><span>near</span></MessageViewport>);
      act(() => measureAll(240));
      expect(row().style.contentVisibility).toBe('');
      act(() => viewport.listener(false));
      expect(row().style.contentVisibility).toBe('auto');
      act(() => viewport.listener(true));
      expect(row().style.contentVisibility).toBe('');
      // The remembered size stays, so the row does not jump on its way back out.
      act(() => viewport.listener(false));
      expect(row().style.containIntrinsicBlockSize).toBe('auto 240px');
    });

    it('does not remember the zero height of a row inside a closed group or a folded section', () => {
      render(<MessageViewport messageUuid="m" enabled={false} skipDistant><span>inside a fold</span></MessageViewport>);
      act(() => measureAll(0));
      act(() => viewport.listener(false));
      expect(row().style.contentVisibility).toBe('');
      expect(row().style.containIntrinsicBlockSize).toBe('');
    });

    it('forgets a height the width made wrong, so a rewrapped row is laid out again', () => {
      render(<div data-chat-scroll><MessageViewport messageUuid="m" enabled={false} skipDistant><span>wrapped</span></MessageViewport></div>);
      act(() => measureAll(300));
      act(() => viewport.listener(false));
      expect(row().style.contentVisibility).toBe('auto');
      act(() => observers.filter(o => o.connected).forEach(o => o.callback([
        { contentRect: { width: 320 } } as unknown as ResizeObserverEntry,
      ], {} as ResizeObserver)));
      expect(row().style.contentVisibility).toBe('');
    });

    it('does nothing at all without the flag', () => {
      render(<MessageViewport messageUuid="m" enabled={false}><span>short chat</span></MessageViewport>);
      act(() => viewport.listeners.forEach(listener => listener(false)));
      expect(viewport.listeners.size).toBe(0);
      expect(row().style.contentVisibility).toBe('');
    });
  });

  it('brings reclaimed rows back and keeps them current while find in chat is open', () => {
    const view = render(<MessageViewport messageUuid="m" enabled reclaim><span>old answer</span></MessageViewport>);
    act(() => measureAll(300));
    act(() => viewport.listener(false));
    expect(screen.queryByText('old answer')).toBeNull();
    act(() => setChatFindOpen(true));
    expect(screen.getByText('old answer')).toBeInTheDocument();
    view.rerender(<MessageViewport messageUuid="m" enabled reclaim><span>edited answer</span></MessageViewport>);
    expect(screen.getByText('edited answer')).toBeInTheDocument();
    act(() => setChatFindOpen(false));
    expect(screen.queryByText('edited answer')).toBeNull();
  });
});
