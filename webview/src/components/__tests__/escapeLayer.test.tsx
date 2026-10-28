import { afterEach, describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';
import { useRef, type RefObject } from 'react';
import { escapeIsAimedAtCard, isEscapeLayerOpen, useEscapeLayer } from '../escapeLayer';
import { Dialog } from '../Dialog';

afterEach(() => { document.body.innerHTML = ''; });

function Layer({ open }: { open: boolean }) {
  useEscapeLayer(open);
  return null;
}

describe('isEscapeLayerOpen', () => {
  it('is false with nothing open', () => {
    document.body.innerHTML = '<main><div id="composer"></div></main>';
    expect(isEscapeLayerOpen()).toBe(false);
  });

  it('counts a passive layer while it says it is open, and not before or after', () => {
    const { rerender, unmount } = render(<Layer open={false} />);
    expect(isEscapeLayerOpen()).toBe(false);
    rerender(<Layer open />);
    expect(isEscapeLayerOpen()).toBe(true);
    rerender(<Layer open={false} />);
    expect(isEscapeLayerOpen()).toBe(false);
    rerender(<Layer open />);
    unmount();
    expect(isEscapeLayerOpen()).toBe(false);
  });

  it('counts two passive layers until both have closed', () => {
    const a = render(<Layer open />);
    const b = render(<Layer open />);
    a.unmount();
    expect(isEscapeLayerOpen()).toBe(true);
    b.unmount();
    expect(isEscapeLayerOpen()).toBe(false);
  });

  it('counts a dismissable layer (a dialog), and markup that says it is a layer', () => {
    const { unmount } = render(<Dialog label="x" onClose={() => {}}><button type="button">ok</button></Dialog>);
    expect(isEscapeLayerOpen()).toBe(true);
    unmount();
    expect(isEscapeLayerOpen()).toBe(false);

    for (const html of ['<div role="dialog"></div>', '<div aria-modal="true"></div>', '<div data-escape-layer></div>']) {
      document.body.innerHTML = html;
      expect(isEscapeLayerOpen()).toBe(true);
    }
  });
});

describe('escapeIsAimedAtCard', () => {
  function setup() {
    let panel!: RefObject<HTMLDivElement>;
    function Host() {
      panel = useRef<HTMLDivElement>(null);
      return (
        <div>
          <textarea aria-label="composer" />
          <div ref={panel} data-testid="card"><button type="button">option</button></div>
        </div>
      );
    }
    const view = render(<Host />);
    return { panel: panel.current, ...view };
  }

  const eventAt = (target: Element | Window, panel: HTMLElement | null) => {
    let aimed: boolean | null = null;
    const listener = (event: Event) => { aimed = escapeIsAimedAtCard(event as KeyboardEvent, panel); };
    window.addEventListener('keydown', listener);
    target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, composed: true }));
    window.removeEventListener('keydown', listener);
    return aimed;
  };

  it('is aimed at the card when focus is inside it', () => {
    const { getByRole } = setup();
    const option = getByRole('button', { name: 'option' });
    option.focus();
    expect(eventAt(option, document.querySelector('[data-testid="card"]'))).toBe(true);
  });

  it('is aimed at the card when focus is nowhere (the body, or the window itself)', () => {
    setup();
    const panel = document.querySelector<HTMLElement>('[data-testid="card"]');
    expect(eventAt(document.body, panel)).toBe(true);
    expect(eventAt(window, panel)).toBe(true);
  });

  it('is not aimed at the card when focus is on another control, the composer above all', () => {
    const { getByRole } = setup();
    const composer = getByRole('textbox', { name: 'composer' });
    composer.focus();
    expect(eventAt(composer, document.querySelector('[data-testid="card"]'))).toBe(false);
    // Focus still on the composer when the key is dispatched at the window.
    expect(eventAt(window, document.querySelector('[data-testid="card"]'))).toBe(false);
  });
});
