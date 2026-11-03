import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import { Streamdown } from 'streamdown';
import { MermaidFallback } from '@/pages/ChatPage/performance/MermaidFallback';
import { mermaid } from '../mermaidPlugin';

const library = vi.hoisted(() => ({
  initialize: vi.fn(),
  render: vi.fn(async () => ({ svg: '<svg data-testid="diagram"></svg>' })),
}));
vi.mock('mermaid', () => ({ default: library }));

describe('the Mermaid plugin', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    document.documentElement.classList.remove('dark');
  });

  afterEach(() => {
    document.documentElement.classList.remove('dark');
  });

  it('fetches Mermaid only when a diagram is drawn', async () => {
    const instance = mermaid.getMermaid();
    expect(library.render).not.toHaveBeenCalled();
    await expect(instance.render('id-1', 'graph TD; A-->B')).resolves.toEqual({ svg: '<svg data-testid="diagram"></svg>' });
    expect(library.render).toHaveBeenCalledWith('id-1', 'graph TD; A-->B');
  });

  it('never lets a diagram or a caller relax what a model\'s text may do', async () => {
    await mermaid.getMermaid({ securityLevel: 'loose', startOnLoad: true }).render('id', 'graph TD');
    const config = library.initialize.mock.calls[0][0];
    expect(config.securityLevel).toBe('strict');
    expect(config.startOnLoad).toBe(false);
    expect(config.suppressErrorRendering).toBe(true);
    expect(config.secure).toContain('securityLevel');
  });

  it('follows the app\'s theme', async () => {
    await mermaid.getMermaid().render('light', 'graph TD');
    expect(library.initialize.mock.lastCall![0].theme).toBe('default');
    document.documentElement.classList.add('dark');
    await mermaid.getMermaid().render('dark', 'graph TD');
    expect(library.initialize.mock.lastCall![0].theme).toBe('dark');
  });

  it('passes a failure on, for the fallback to take', async () => {
    library.render.mockRejectedValueOnce(new Error('Parse error'));
    await expect(mermaid.getMermaid().render('id', 'not a diagram')).rejects.toThrow('Parse error');
  });
});

describe('a Mermaid fence in a reply', () => {
  const reply = '```mermaid\ngraph TD; A-->B\n```';

  beforeEach(() => {
    vi.clearAllMocks();
    // Streamdown waits until the block is near the viewport; here it always is.
    vi.stubGlobal('IntersectionObserver', class {
      private readonly callback: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.callback = callback;
      }
      observe() {
        this.callback([{ isIntersecting: true } as IntersectionObserverEntry], this as unknown as IntersectionObserver);
      }
      disconnect() {}
      takeRecords() {
        return [];
      }
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('falls back to its source when it cannot be drawn', async () => {
    library.render.mockRejectedValue(new Error('Parse error'));
    render(<Streamdown mode="static" plugins={{ mermaid }} mermaid={{ errorComponent: MermaidFallback }}>{reply}</Streamdown>);
    await waitFor(() => expect(document.querySelector('[data-mermaid-fallback]')).not.toBeNull(), { timeout: 4000 });
    expect(screen.getByText('graph TD; A-->B')).toBeInTheDocument();
    expect(document.querySelector('[data-mermaid-fallback]')).toHaveAttribute('title', 'Parse error');
    library.render.mockReset();
  });
});
