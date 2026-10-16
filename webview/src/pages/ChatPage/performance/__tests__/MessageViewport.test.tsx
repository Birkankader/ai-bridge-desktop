import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MessageViewport } from '../MessageViewport';
import { PANEL_VISIBILITY_EVENT } from '../usePageActivity';

const viewport = vi.hoisted(() => ({ listener: (_visible: boolean) => {}, stop: vi.fn() }));
vi.mock('../observeMessageViewport', () => ({
  observeMessageViewport: (_element: HTMLElement, listener: (visible: boolean) => void) => {
    viewport.listener = listener;
    return viewport.stop;
  },
}));

let measure: ResizeObserverCallback;
let hidden = false;
const native = window as Window & { __AI_BRIDGE_PANEL_VISIBLE__?: boolean };

beforeEach(() => {
  hidden = false;
  delete native.__AI_BRIDGE_PANEL_VISIBLE__;
  vi.spyOn(document, 'hidden', 'get').mockImplementation(() => hidden);
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: ResizeObserverCallback) { measure = callback; }
    observe() {}
    disconnect() {}
  });
});
afterEach(() => {
  cleanup();
  delete native.__AI_BRIDGE_PANEL_VISIBLE__;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('MessageViewport', () => {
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
    act(() => measure([{ borderBoxSize: [{ blockSize: 360 }] } as unknown as ResizeObserverEntry], {} as ResizeObserver));
    act(() => viewport.listener(false));
    const message = view.container.querySelector<HTMLElement>('[data-message-uuid]')!;
    expect(message.style.containIntrinsicBlockSize).toBe('auto 360px');
    expect(scroll.scrollTop).toBe(740);
    act(() => viewport.listener(true));
    expect(scroll.scrollTop).toBe(740);
  });

  it('wakes only the messages a selection reaches into, so the rest keep their layout', () => {
    render(<>
      <MessageViewport messageUuid="selected" enabled><span>picked text</span></MessageViewport>
      <MessageViewport messageUuid="other" enabled><span>untouched</span></MessageViewport>
    </>);
    const message = (uuid: string) => document.querySelector<HTMLElement>(`[data-message-uuid="${uuid}"]`)!;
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
});
