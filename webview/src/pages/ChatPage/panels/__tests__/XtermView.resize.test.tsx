import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render } from '@testing-library/react';

/**
 * A fake terminal that behaves like xterm where these tests care: `fit()` resizes it and
 * `onResize` fires only for a real size change, exactly as xterm does.
 */
const xterm = vi.hoisted(() => {
  const resizeHandlers: Array<(size: { cols: number; rows: number }) => void> = [];
  const fit = vi.fn();
  const term = {
    cols: 80,
    rows: 24,
    options: {} as Record<string, unknown>,
    buffer: { active: { viewportY: 0, baseY: 0 } },
    loadAddon: vi.fn(),
    open: vi.fn(),
    dispose: vi.fn(),
    write: vi.fn(),
    paste: vi.fn(),
    getSelection: vi.fn(() => ''),
    clearSelection: vi.fn(),
    registerLinkProvider: vi.fn(() => ({ dispose: vi.fn() })),
    scrollToBottom: vi.fn(),
    attachCustomKeyEventHandler: vi.fn(),
    onData: vi.fn(() => ({ dispose: vi.fn() })),
    onSelectionChange: vi.fn(() => ({ dispose: vi.fn() })),
    onResize: vi.fn((callback: (size: { cols: number; rows: number }) => void) => {
      resizeHandlers.push(callback);
      return {
        dispose: () => {
          const at = resizeHandlers.indexOf(callback);
          if (at >= 0) resizeHandlers.splice(at, 1);
        },
      };
    }),
  };
  const fitTo = (cols: number, rows: number) => {
    if (term.cols === cols && term.rows === rows) return;
    term.cols = cols;
    term.rows = rows;
    for (const handler of [...resizeHandlers]) handler({ cols, rows });
  };
  const reset = () => {
    term.cols = 80;
    term.rows = 24;
    resizeHandlers.length = 0;
    fit.mockClear();
  };
  return { term, fit, fitTo, reset };
});

/** A ResizeObserver the tests can fire by hand; the setup stub never does. */
const observers = vi.hoisted(() => {
  const live: Array<{ trigger: () => void }> = [];
  class FakeResizeObserver implements ResizeObserver {
    private readonly callback: ResizeObserverCallback;
    constructor(callback: ResizeObserverCallback) {
      this.callback = callback;
      live.push(this);
    }
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
    trigger(): void {
      this.callback([], this);
    }
  }
  return { live, FakeResizeObserver };
});

vi.mock('@xterm/xterm', () => ({
  Terminal: class {
    constructor() {
      return xterm.term;
    }
  },
}));

vi.mock('@xterm/addon-fit', () => ({
  FitAddon: class {
    fit() {
      xterm.fit();
      xterm.fitTo(130, 12);
    }
  },
}));

import XtermView from '../XtermView';

function view(onResize = vi.fn()) {
  const rendered = render(
    <XtermView
      terminalId="t1"
      dark={false}
      fontSize={14}
      platform={null}
      onInput={vi.fn()}
      onResize={onResize}
      register={vi.fn()}
    />,
  );
  const host = rendered.container.querySelector('.workbench-terminal-host') as HTMLElement;
  return { ...rendered, host, onResize };
}

function sizeTo(host: HTMLElement, width: number, height: number) {
  Object.defineProperty(host, 'clientWidth', { configurable: true, value: width });
  Object.defineProperty(host, 'clientHeight', { configurable: true, value: height });
}

describe('the terminal size', () => {
  beforeEach(() => {
    xterm.reset();
    observers.live.length = 0;
    vi.stubGlobal('ResizeObserver', observers.FakeResizeObserver);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('does not fit while the panel has no size, which would shrink the shell to 2x1', () => {
    // jsdom gives every element 0x0, which is what a hidden panel measures.
    const { onResize } = view();
    expect(xterm.fit).not.toHaveBeenCalled();
    expect(onResize).not.toHaveBeenCalled();
  });

  it('fits once it has a size and tells the host those columns and rows', () => {
    const { host, onResize } = view();
    expect(xterm.fit).not.toHaveBeenCalled();
    sizeTo(host, 1016, 232);
    observers.live[observers.live.length - 1].trigger();
    expect(xterm.fit).toHaveBeenCalled();
    expect(onResize).toHaveBeenCalledWith('t1', 130, 12);
  });
});
