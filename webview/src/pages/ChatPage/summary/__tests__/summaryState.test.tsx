import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => 'window-a' }));

import { closePanels, openPanel, resetPanelLayout, setPanelDock, setPanelOpen } from '../../panels/panelState';
import { SummaryButton } from '../SummaryButton';
import { closeSummary, resetSummary, setSummaryRoom, summaryPlace, toggleSummary } from '../summaryState';

const WIDE = { offered: true, room: true, covered: false };
const NARROW = { offered: true, room: false, covered: false };

beforeEach(() => {
  window.localStorage.clear();
  resetPanelLayout();
  resetSummary();
});
afterEach(cleanup);

describe('where the summary stands', () => {
  it('stands beside the chat by itself in a Git project, and nowhere else', () => {
    expect(summaryPlace()).toBeNull();
    setSummaryRoom({ ...WIDE, offered: false });
    expect(summaryPlace()).toBeNull();
    setSummaryRoom(WIDE);
    expect(summaryPlace()).toBe('beside');
  });

  it('stays closed once closed, also after the app starts again', () => {
    setSummaryRoom(WIDE);
    closeSummary();
    expect(summaryPlace()).toBeNull();
    resetSummary();
    setSummaryRoom(WIDE);
    expect(summaryPlace()).toBeNull();
    toggleSummary();
    expect(summaryPlace()).toBe('beside');
    resetSummary();
    setSummaryRoom(WIDE);
    expect(summaryPlace()).toBe('beside');
  });

  it('gives its place to the side dock and the board, and comes back when they close', () => {
    setSummaryRoom(WIDE);
    setPanelOpen('changes', true);
    expect(summaryPlace()).toBeNull();
    closePanels();
    expect(summaryPlace()).toBe('beside');
    setSummaryRoom({ ...WIDE, covered: true });
    expect(summaryPlace()).toBeNull();
    // Panels at the foot take no room beside the chat.
    setSummaryRoom(WIDE);
    setPanelDock('bottom');
    setPanelOpen('terminal', true);
    expect(summaryPlace()).toBe('beside');
  });

  it('does not open by itself where there is no room, and by hand only for a visit', () => {
    setSummaryRoom(NARROW);
    expect(summaryPlace()).toBeNull();
    toggleSummary();
    expect(summaryPlace()).toBe('over');
    toggleSummary();
    expect(summaryPlace()).toBeNull();
    // Closing it there is no word about a wide window.
    toggleSummary();
    setSummaryRoom(WIDE);
    expect(summaryPlace()).toBe('beside');
    setSummaryRoom(NARROW);
    expect(summaryPlace()).toBeNull();
  });
});

describe('the button of the summary', () => {
  const button = () => screen.queryByRole('button', { name: 'Show or hide the project summary' });

  it('is there only where there is a summary, and says whether it is shown', () => {
    render(<SummaryButton />);
    expect(button()).toBeNull();
    act(() => setSummaryRoom(WIDE));
    expect(button()).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(button()!);
    expect(button()).toHaveAttribute('aria-pressed', 'false');
  });

  it('puts away a panel that stands in its place', () => {
    render(<SummaryButton />);
    act(() => {
      setSummaryRoom(WIDE);
      setPanelOpen('files', true);
    });
    expect(button()).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(button()!);
    expect(openPanel()).toBeNull();
    expect(button()).toHaveAttribute('aria-pressed', 'true');
  });
});
