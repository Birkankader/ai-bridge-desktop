import { fireEvent, render, screen } from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ContextWindowUsage } from '@/hooks/chatStream/types';
import { ContextWindowTag } from '../ContextWindowTag';

const { sheet, requestTool } = vi.hoisted(() => ({
  sheet: {
    usage: null as null | ContextWindowUsage,
    compaction: false,
  },
  requestTool: vi.fn(),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ contextWindowUsage: sheet.usage }),
}));
vi.mock('@/components/ConversationTools/ConversationToolsHost', () => ({
  useConversationTools: () => ({ native: sheet.compaction, rewind: false, compaction: sheet.compaction }),
  requestConversationTool: requestTool,
}));
// The tooltip's text is part of what this reading says, so it is drawn without waiting for a hover.
vi.mock('@tippyjs/react/headless', () => ({
  default: ({ render: tip, children }: { render: (attrs: object) => ReactNode; children: ReactElement }) => (
    <>{children}{tip({})}</>
  ),
}));

const usage = { totalTokens: 1000, contextWindow: 100_000, maxOutputTokens: 0 };
const gauge = () => screen.getByRole('button', { name: /% used/ });

describe('ContextWindowTag', () => {
  beforeEach(() => { sheet.usage = null; sheet.compaction = false; requestTool.mockClear(); });

  it('shows the share of the last prompt the provider served from its cache', () => {
    sheet.usage = { ...usage, cachedPromptTokens: 750 };
    render(<ContextWindowTag />);
    expect(screen.getByText('75% of the last prompt came from the provider\'s cache.')).toBeInTheDocument();
    expect(screen.getByText('75% cache')).toBeInTheDocument();
    expect(gauge()).toHaveAccessibleName(expect.stringContaining('75% cache'));
  });

  it('says nothing about a cache when the provider said nothing', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    expect(screen.queryByText(/cache/i)).toBeNull();
    expect(gauge().getAttribute('aria-label')).not.toMatch(/cache/i);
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

  it('lists what the last prompt was made of, with each part\'s share', () => {
    sheet.usage = {
      ...usage,
      breakdown: { images: 2, parts: [{ id: 'rules', tokens: 250 }, { id: 'toolOutput', tokens: 750 }] },
    };
    render(<ContextWindowTag />);
    const parts = screen.getByRole('list', { name: 'The last prompt, split by size (estimate):' });
    expect(parts).toHaveTextContent('Rules, skills and environment250 · 25%');
    expect(parts).toHaveTextContent('Tool calls and results750 · 75%');
    expect(screen.getByText('It also holds 2 images; their tokens are spread over the rows above.')).toBeInTheDocument();
  });

  it('says how many turns are left before the chat is summarized', () => {
    sheet.usage = { ...usage, turnsLeft: 1 };
    const { rerender } = render(<ContextWindowTag />);
    expect(screen.getByText('About 1 more turn like the recent ones, then it is summarized.')).toBeInTheDocument();
    sheet.usage = { ...usage, turnsLeft: 0 };
    rerender(<ContextWindowTag />);
    expect(screen.getByText('It will be summarized when the next turn starts.')).toBeInTheDocument();
  });

  it('says nothing about parts or turns it was not told', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    expect(screen.queryByRole('list')).toBeNull();
    expect(screen.queryByText(/more turn/)).toBeNull();
  });

  it('can be reached from the keyboard, and stays a reading that compacts nothing', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    const button = gauge();
    button.focus();
    expect(button).toHaveFocus();
    fireEvent.click(button);
    expect(requestTool).not.toHaveBeenCalled();
  });

  it('says where the summary starts when the core named the size', () => {
    sheet.usage = { ...usage, totalTokens: 50_000, compactAt: 200_000 };
    render(<ContextWindowTag />);
    expect(screen.getByText(`It is summarized at about ${(200_000).toLocaleString()} tokens; 25% of the way there.`)).toBeInTheDocument();
    expect(screen.queryByText(/until auto-compact/)).toBeNull();
  });

  it('keeps the share of the window when no size was named', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    expect(screen.getByText(/% of context remaining until auto-compact/)).toBeInTheDocument();
  });

  it('opens the compaction preview from its details where the chat can compact', () => {
    sheet.usage = usage;
    sheet.compaction = true;
    render(<ContextWindowTag />);
    fireEvent.click(screen.getByRole('button', { name: 'Summarize now…' }));
    expect(requestTool).toHaveBeenCalledWith('compaction');
    expect(screen.queryByText('Type /compact to compact it now.')).toBeNull();
  });

  it('names /compact where there is no preview to open', () => {
    sheet.usage = usage;
    render(<ContextWindowTag />);
    expect(screen.queryByRole('button', { name: 'Summarize now…' })).toBeNull();
    expect(screen.getByText('Type /compact to compact it now.')).toBeInTheDocument();
  });
});
