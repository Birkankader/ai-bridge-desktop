import { describe, it, expect } from 'vitest';
import { render, fireEvent } from '@testing-library/react';
import { MessageBox } from '../MessageBox';

function renderBox(collapsible = true) {
  const r = render(<MessageBox collapsible={collapsible}><a href="#x">body</a></MessageBox>);
  const box = r.container.querySelector('.bg-surface-hover') as HTMLElement;
  return { ...r, box };
}

describe('MessageBox', () => {
  it('shows at most 280px until expanded', () => {
    const { box } = renderBox();
    expect(box.className).toContain('max-h-[280px]');
    expect(box).toHaveAttribute('aria-expanded', 'false');
  });

  it('caps an expanded box at 80vh and scrolls inside it', () => {
    const { box } = renderBox();
    fireEvent.click(box);
    expect(box.className).toContain('max-h-[80vh]');
    expect(box.className).toContain('overflow-y-auto');
    expect(box.className).toContain('overscroll-contain');
    expect(box.className).not.toContain('max-h-[280px]');
    expect(box).toHaveAttribute('aria-expanded', 'true');
  });

  it('expands and collapses from the keyboard, and leaves keys inside it alone', () => {
    const { box, getByRole } = renderBox();
    expect(box).toHaveAttribute('tabindex', '0');
    fireEvent.keyDown(box, { key: 'Enter' });
    expect(box).toHaveAttribute('aria-expanded', 'true');
    fireEvent.keyDown(box, { key: ' ' });
    expect(box).toHaveAttribute('aria-expanded', 'false');
    fireEvent.keyDown(getByRole('link'), { key: 'Enter' });
    expect(box).toHaveAttribute('aria-expanded', 'false');
    fireEvent.keyDown(box, { key: 'a' });
    expect(box).toHaveAttribute('aria-expanded', 'false');
  });

  it('keeps the same DOM node across an expand toggle', () => {
    // Wrapping the box conditionally would change the shape of the tree, and
    // React rebuilds it when that happens — throwing away its scroll position,
    // and the caret of anything focused inside, on every click.
    const { box, container } = renderBox();
    fireEvent.click(box);
    expect(container.querySelector('.bg-surface-hover')).toBe(box);
  });

  it('leaves a non-collapsible box alone entirely', () => {
    const { box } = renderBox(false);
    expect(box.className).not.toContain('max-h-');
    expect(box).not.toHaveAttribute('tabindex');
    expect(box).not.toHaveAttribute('aria-expanded');
    fireEvent.click(box);
    expect(box.className).not.toContain('max-h-');
  });
});
