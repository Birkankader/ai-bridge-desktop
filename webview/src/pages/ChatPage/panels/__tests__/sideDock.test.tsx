import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

const panel = vi.hoisted(() => ({ id: 'window-a' }));
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => panel.id }));
// The panels themselves are not this test's subject: each is a marker that says it is mounted.
vi.mock('../TerminalPanel', () => ({ TerminalPanel: () => <div data-testid="terminal" /> }));
vi.mock('../FilesPanel', () => ({ FilesPanel: () => <div data-testid="files" /> }));
vi.mock('../PreviewPanel', () => ({ PreviewPanel: () => <div data-testid="preview" /> }));
vi.mock('../ChangesPanel', () => ({ ChangesPanel: () => <div data-testid="changes" /> }));

import { PanelsButton } from '../../SessionHeader/PanelsButton';
import { BottomPanelHost } from '../BottomPanelHost';
import { PanelChrome } from '../PanelChrome';
import { setRemoteContentHidden } from '@/api/bridge/remoteContent';
import {
  SIDE_DEFAULT_PX,
  SIDE_MAX_PX,
  SIDE_MIN_PX,
  clampSideWidth,
  isPanelOpen,
  openPanel,
  panelDock,
  resetPanelLayout,
  setPanelDock,
  setPanelOpen,
  setSidePanelWidth,
  sidePanelWidth,
  toggleLastPanel,
} from '../panelState';

beforeEach(() => {
  panel.id = 'window-a';
  window.localStorage.clear();
  resetPanelLayout();
});
afterEach(cleanup);

const host = () => document.querySelector('[data-panel-host]') as HTMLElement | null;

describe('on a device that does not see file contents', () => {
  afterEach(() => act(() => setRemoteContentHidden(false)));

  it('says over the panel that the blocks are hidden text, and nothing in a window', () => {
    render(<BottomPanelHost />);
    act(() => setPanelOpen('files', true));
    expect(document.querySelector('[data-contents-hidden]')).toBeNull();
    act(() => setRemoteContentHidden(true));
    expect(document.querySelector('[data-contents-hidden]')?.textContent).toMatch(/hidden on this device/);
    expect(screen.getByTestId('files')).toBeTruthy();
  });
});

describe('the side dock of the panels', () => {
  it('mounts nothing until a panel is opened, then shows a tab for each panel beside the chat', () => {
    render(<BottomPanelHost top={44} end={0} />);
    expect(host()).toBeNull();
    act(() => setPanelOpen('terminal', true));
    expect(host()!.getAttribute('data-panel-host')).toBe('right');
    expect(host()!.style.top).toBe('44px');
    const tabs = screen.getAllByRole('tab');
    expect(tabs.map(tab => tab.getAttribute('data-panel-tab'))).toEqual(['changes', 'canvas', 'notes', 'terminal', 'files', 'preview']);
    expect(screen.getByRole('tab', { name: 'Terminal' }).getAttribute('aria-selected')).toBe('true');

    fireEvent.click(screen.getByRole('tab', { name: 'Files' }));
    expect(openPanel()).toBe('files');
    expect(isPanelOpen('terminal')).toBe(false);
    expect(screen.getByRole('tab', { name: 'Files' }).getAttribute('aria-selected')).toBe('true');
  });

  it('is one stop of the Tab key, whose arrows move the focus and whose Enter opens the panel', () => {
    render(<BottomPanelHost />);
    act(() => setPanelOpen('files', true));
    const tab = (name: string) => screen.getByRole('tab', { name });
    // Only the open panel's tab is in the Tab order, and each tab names the panel it controls.
    expect(screen.getAllByRole('tab').map(each => each.tabIndex)).toEqual([-1, -1, -1, -1, 0, -1]);
    expect(tab('Files').getAttribute('aria-controls')).toBe('side-dock-panel-files');

    tab('Files').focus();
    fireEvent.keyDown(tab('Files'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(tab('Preview'));
    // Moving the focus opens nothing: a panel's first opening starts its work.
    expect(openPanel()).toBe('files');
    fireEvent.keyDown(tab('Preview'), { key: 'Home' });
    fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(document.activeElement).toBe(tab('Preview'));
    fireEvent.keyDown(tab('Preview'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(screen.getAllByRole('tab')[0]);
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowLeft' });
    expect(document.activeElement).toBe(tab('Preview'));
    fireEvent.keyDown(tab('Preview'), { key: 'Home' });
    expect(document.activeElement).toBe(screen.getAllByRole('tab')[0]);

    // A button's Enter and Space are its click.
    fireEvent.keyDown(tab('Terminal'), { key: 'ArrowLeft' });
    fireEvent.click(tab('Terminal'));
    expect(openPanel()).toBe('terminal');
    expect(tab('Terminal').tabIndex).toBe(0);
  });

  it('keeps the panels mounted when it is closed, and when it moves to the bottom and back', () => {
    render(<BottomPanelHost />);
    act(() => setPanelOpen('files', true));
    const terminal = screen.getByTestId('terminal');
    fireEvent.click(screen.getByRole('button', { name: 'Close panel' }));
    expect(openPanel()).toBeNull();
    expect(host()!.className).toBe('hidden');
    expect(screen.getByTestId('terminal')).toBe(terminal);
    expect(screen.queryByRole('tablist')).toBeNull();

    act(() => toggleLastPanel());
    expect(openPanel()).toBe('files');
    fireEvent.click(screen.getByRole('button', { name: 'Dock the panels at the bottom' }));
    expect(panelDock()).toBe('bottom');
    expect(host()!.className).toBe('contents');
    expect(screen.queryByRole('tablist')).toBeNull();
    // The same elements: moving the dock starts no panel again (a terminal keeps its shells).
    expect(screen.getByTestId('terminal')).toBe(terminal);
    expect(window.localStorage.getItem('aibridge:panel:dock:window-a')).toBe('bottom');

    act(() => setPanelDock('right'));
    expect(screen.getByRole('tablist')).toBeTruthy();
    expect(screen.getByTestId('terminal')).toBe(terminal);
  });

  it('opens the changes first, before any panel was opened in the window', () => {
    render(<><PanelsButton /><BottomPanelHost /></>);
    fireEvent.click(screen.getByRole('button', { name: 'Show or hide the panels' }));
    expect(openPanel()).toBe('changes');
  });

  it('a window that chose the bottom keeps it, and another window keeps its own choice', () => {
    setPanelDock('bottom');
    resetPanelLayout();
    expect(panelDock()).toBe('bottom');
    panel.id = 'window-b';
    resetPanelLayout();
    expect(panelDock()).toBe('right');
  });

  it('is resized from its edge with the keyboard, within its limits, and remembers the width', () => {
    expect(clampSideWidth(10)).toBe(SIDE_MIN_PX);
    expect(clampSideWidth(99_999)).toBe(SIDE_MAX_PX);
    expect(clampSideWidth(Number.NaN)).toBe(SIDE_DEFAULT_PX);
    render(<BottomPanelHost />);
    act(() => setPanelOpen('terminal', true));
    const grip = screen.getByRole('separator', { name: 'Resize the side panel' });
    fireEvent.keyDown(grip, { key: 'ArrowLeft' });
    expect(sidePanelWidth()).toBe(SIDE_DEFAULT_PX + 16);
    expect(grip).toHaveAttribute('aria-valuenow', String(SIDE_DEFAULT_PX + 16));
    expect(host()!.style.width).toContain(`${SIDE_DEFAULT_PX + 16}px`);
    expect(window.localStorage.getItem('aibridge:panel:sideWidth:window-a')).toBe(String(SIDE_DEFAULT_PX + 16));
    fireEvent.doubleClick(grip);
    expect(sidePanelWidth()).toBe(SIDE_DEFAULT_PX);
    act(() => setSidePanelWidth(5, false));
    expect(sidePanelWidth()).toBe(SIDE_MIN_PX);
  });

  it('gives a panel its own grip and close only at the bottom', () => {
    const { rerender } = render(<PanelChrome id="files" title="Files" height={260} onHeight={() => {}} onClose={() => {}} footer={<span>branch</span>}>content</PanelChrome>);
    // On the side it is its tab's panel, and the dock has the grip and the close button.
    expect(screen.getByRole('tabpanel', { name: 'Files' }).id).toBe('side-dock-panel-files');
    expect(screen.queryByRole('separator')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Close panel' })).toBeNull();
    expect(screen.getByText('branch')).toBeTruthy();

    act(() => setPanelDock('bottom'));
    rerender(<PanelChrome id="files" title="Files" height={260} onHeight={() => {}} onClose={() => {}} footer={<span>branch</span>}>content</PanelChrome>);
    expect(screen.getByRole('separator', { name: 'Resize panel' })).toBeTruthy();
    expect(screen.queryByRole('tabpanel')).toBeNull();
    expect(screen.getByRole('button', { name: 'Close panel' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Dock the panels on the side' }));
    expect(panelDock()).toBe('right');
  });

  it("gives the focus to the header's button when its own goes: closed, or moved to the other place", () => {
    render(<><PanelsButton /><BottomPanelHost /></>);
    const press = (name: string) => {
      const button = screen.getByRole('button', { name });
      button.focus();
      fireEvent.click(button);
      expect(screen.getByRole('button', { name: 'Show or hide the panels' })).toHaveFocus();
    };
    act(() => setPanelOpen('files', true));
    press('Close panel');
    act(() => setPanelOpen('files', true));
    press('Dock the panels at the bottom');
    cleanup();

    render(<><PanelsButton /><PanelChrome id="files" title="Files" height={260} onHeight={() => {}} onClose={() => {}}>content</PanelChrome></>);
    press('Close panel');
    press('Dock the panels on the side');
  });

  it('counts the changed files on the Changes tab, and what waits for an answer instead', () => {
    const applied = { path: '/repo/a.ts', added: 2, removed: 1, toolUseIds: ['t1'], status: 'applied' as const };
    const rejected = { path: '/repo/b.ts', added: 0, removed: 0, toolUseIds: ['t2'], status: 'rejected' as const };
    const waiting = { path: '/repo/c.ts', added: 4, removed: 0, toolUseIds: ['t3'], status: 'pending' as const };
    const { rerender } = render(<BottomPanelHost changes={[]} />);
    act(() => setPanelOpen('terminal', true));
    expect(document.querySelector('[data-changes-count]')).toBeNull();

    rerender(<BottomPanelHost changes={[applied, rejected]} />);
    const count = () => document.querySelector('[data-changes-count]') as HTMLElement;
    expect(count().textContent).toBe('1');
    expect(screen.getByRole('tab', { name: 'Changes 1 file changed' })).toBeTruthy();

    rerender(<BottomPanelHost changes={[applied, rejected, waiting]} />);
    expect(count().textContent).toBe('1');
    expect(screen.getByRole('tab', { name: 'Changes 1 waiting' })).toBeTruthy();

    fireEvent.click(screen.getByRole('tab', { name: /^Changes/ }));
    expect(openPanel()).toBe('changes');
  });
});
