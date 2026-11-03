import { render, screen } from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ContextWindowTag } from '../ContextWindowTag';

const { sheet } = vi.hoisted(() => ({
  sheet: {
    usage: null as null | { totalTokens: number; contextWindow: number; maxOutputTokens: number; cachedPromptTokens?: number },
  },
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ contextWindowUsage: sheet.usage }),
}));
// The tooltip's text is part of what this reading says, so it is drawn without waiting for a hover.
vi.mock('@tippyjs/react/headless', () => ({
  default: ({ render: tip, children }: { render: (attrs: object) => ReactNode; children: ReactElement }) => (
    <>{children}{tip({})}</>
  ),
}));

const usage = { totalTokens: 1000, contextWindow: 100_000, maxOutputTokens: 0 };

describe('ContextWindowTag', () => {
  beforeEach(() => { sheet.usage = null; });

  it('shows the share of the last prompt the provider served from its cache', () => {
    sheet.usage = { ...usage, cachedPromptTokens: 750 };
    render(<ContextWindowTag />);
    expect(screen.getByText('75% of the last prompt came from the provider\'s cache.')).toBeInTheDocument();
    expect(screen.getByText('75% cache')).toBeInTheDocument();
    expect(screen.getByRole('img')).toHaveAccessibleName(expect.stringContaining('75% cache'));
  });

  it('says nothing about a cache when the provider said nothing', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    expect(screen.queryByText(/cache/i)).toBeNull();
    expect(screen.getByRole('img').getAttribute('aria-label')).not.toMatch(/cache/i);
  });

  it('shows a reported zero as 0%, which is not the same as nothing reported', () => {
    sheet.usage = { ...usage, cachedPromptTokens: 0 };
    render(<ContextWindowTag />);
    expect(screen.getByText('0% cache')).toBeInTheDocument();
  });

  it('never claims more than the whole prompt', () => {
    sheet.usage = { ...usage, cachedPromptTokens: 5000 };
    render(<ContextWindowTag />);
    expect(screen.getByText('100% cache')).toBeInTheDocument();
  });

  it('has no share to show before any tokens are counted', () => {
    sheet.usage = { ...usage, totalTokens: 0, cachedPromptTokens: 0 };
    render(<ContextWindowTag />);
    expect(screen.queryByText(/cache/i)).toBeNull();
  });
});
