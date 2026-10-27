import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ContextMenuHost } from '../ContextMenuHost';
import { Dialog } from '../../Dialog';
import { provideMessageText } from '../messageTextSource';
import { INSERT_INTO_COMPOSER_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';
import { isMac } from '@/config/environment';

const clipboard = { writeText: vi.fn(() => Promise.resolve()), readText: vi.fn(() => Promise.resolve('pasted')) };
let execCommand: ReturnType<typeof vi.fn>;
let stopProviding: () => void;

function transcript() {
  return render(
    <>
      <ContextMenuHost />
      <div data-chat-scroll>
        <div data-message-uuid="m1"><p>hello world</p></div>
        <div data-message-uuid="m2"><div data-streamdown="code-block"><pre>npm test</pre></div></div>
      </div>
      <div data-testid="empty" />
      <input aria-label="field" defaultValue="some text" />
    </>,
  );
}

function select(node: Node) {
  const range = document.createRange();
  range.selectNodeContents(node);
  document.getSelection()!.removeAllRanges();
  document.getSelection()!.addRange(range);
}

/** Right-click [target]; returns whether the browser's own menu was suppressed. */
function rightClick(target: Element, init: MouseEventInit = {}): boolean {
  const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 40, clientY: 40, ...init });
  act(() => { target.dispatchEvent(event); });
  return event.defaultPrevented;
}

const items = () => screen.getAllByRole('menuitem').map(item => item.textContent);

beforeEach(() => {
  Object.defineProperty(navigator, 'clipboard', { value: clipboard, configurable: true });
  execCommand = vi.fn(() => true);
  Object.defineProperty(document, 'execCommand', { value: execCommand, configurable: true });
  stopProviding = provideMessageText(uuid => (uuid === 'm1' ? '**hello** world' : null));
});

afterEach(() => {
  stopProviding();
  cleanup();
  vi.clearAllMocks();
  document.getSelection()?.removeAllRanges();
});

describe('ContextMenuHost', () => {
  it('replaces the browser menu on a selection with copy, quote and the message commands', async () => {
    transcript();
    const text = screen.getByText('hello world');
    select(text);
    expect(rightClick(text)).toBe(true);
    expect(items()).toEqual([`Copy${isMac() ? '⌘C' : 'Ctrl+C'}`, 'Quote in reply', 'Copy message', 'Select message']);

    await act(async () => { fireEvent.click(screen.getAllByRole('menuitem')[0]); });
    expect(clipboard.writeText).toHaveBeenCalledWith('hello world');
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('quotes the selection into the composer', async () => {
    transcript();
    const text = screen.getByText('hello world');
    select(text);
    rightClick(text);
    const inserted = vi.fn();
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);
    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: 'Quote in reply' })); });
    window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, inserted);
    expect((inserted.mock.calls[0][0] as CustomEvent).detail).toEqual({ text: '> hello world\n\n' });
  });

  it('copies a whole message as written, without any selection', async () => {
    transcript();
    rightClick(screen.getByText('hello world'));
    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: 'Copy message' })); });
    expect(clipboard.writeText).toHaveBeenCalledWith('**hello** world');
  });

  it('copies just the code block under the pointer', async () => {
    transcript();
    rightClick(screen.getByText('npm test'));
    expect(items()).toEqual(['Copy code block', 'Select message']);
    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: 'Copy code block' })); });
    expect(clipboard.writeText).toHaveBeenCalledWith('npm test');
  });

  it('runs the highlighted item from the keyboard and closes on Escape', async () => {
    transcript();
    rightClick(screen.getByText('hello world'));
    fireEvent.keyDown(window, { key: 'ArrowDown' });
    await act(async () => { fireEvent.keyDown(window, { key: 'Enter' }); });
    expect(clipboard.writeText).toHaveBeenCalledWith('**hello** world');

    rightClick(screen.getByText('hello world'));
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('shows nothing on empty space, and leaves Shift+right-click to the browser', () => {
    transcript();
    expect(rightClick(screen.getByTestId('empty'))).toBe(true);
    expect(screen.queryByRole('menu')).toBeNull();
    expect(rightClick(screen.getByText('hello world'), { shiftKey: true })).toBe(false);
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('edits a text field: cut, copy, paste and select all', async () => {
    transcript();
    const field = screen.getByLabelText('field') as HTMLInputElement;
    field.focus();
    field.setSelectionRange(0, 4);
    rightClick(field);
    expect(items().map(label => label?.replace(/(⌘|Ctrl\+)[A-Z]$/, ''))).toEqual(['Cut', 'Copy', 'Paste', 'Select all']);

    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: /^Cut/ })); });
    expect(execCommand).toHaveBeenCalledWith('delete');
    expect(clipboard.writeText).toHaveBeenCalledWith('some');

    rightClick(field);
    await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: /^Paste/ })); });
    expect(clipboard.readText).toHaveBeenCalled();
    expect(execCommand).toHaveBeenCalledWith('insertText', false, 'pasted');
  });

  it('opens above an open dialog, and Escape closes only the menu', () => {
    const closeDialog = vi.fn();
    render(
      <>
        <ContextMenuHost />
        <Dialog label="Settings" onClose={closeDialog}>
          <input aria-label="setting" defaultValue="GLM-5.3-Flash" />
        </Dialog>
      </>,
    );
    const field = screen.getByLabelText('setting');
    field.focus();
    rightClick(field);
    const dialogLayer = screen.getByRole('dialog').parentElement!;
    expect(Number(screen.getByRole('menu').style.zIndex)).toBeGreaterThan(Number(dialogLayer.style.zIndex));

    fireEvent.keyDown(field, { key: 'Escape' });
    expect(screen.queryByRole('menu')).toBeNull();
    expect(closeDialog).not.toHaveBeenCalled();
    expect(field).toHaveFocus();
  });

  it('asks the IDE for its native paste instead of reading the clipboard inside JCEF', async () => {
    const notify = vi.fn();
    (window as unknown as { __notifyStreamingState?: (state: string) => void }).__notifyStreamingState = notify;
    try {
      transcript();
      const field = screen.getByLabelText('field');
      field.focus();
      rightClick(field);
      await act(async () => { fireEvent.click(screen.getByRole('menuitem', { name: /^Paste/ })); });
      expect(notify).toHaveBeenCalledWith('paste');
      expect(clipboard.readText).not.toHaveBeenCalled();
      expect(field).toHaveFocus();
    } finally {
      delete (window as unknown as { __notifyStreamingState?: unknown }).__notifyStreamingState;
    }
  });
});
