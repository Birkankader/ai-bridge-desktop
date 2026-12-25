import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { createRef, type RefObject } from 'react';
import { ChatFindBar } from '../ChatFindBar';
import { isChatFindOpen } from '../chatFindState';
import { isTerminalTarget } from '@/utils/browserGuard';
import { isEscapeLayerOpen, keyboardIsBusyElsewhere } from '@/components/escapeLayer';

const QUERY_DELAY = 150;

function setup(html = '<p>alpha beta</p><p>beta gamma</p><p>beta</p>') {
  const transcript = createRef<HTMLElement>() as RefObject<HTMLElement> & { current: HTMLElement };
  const onClosed = vi.fn();
  const scroller = document.createElement('div');
  scroller.innerHTML = html;
  document.body.append(scroller);
  transcript.current = scroller;
  render(<ChatFindBar transcript={transcript} sessionId="s1" top={0} onClosed={onClosed} />);
  return { onClosed, scroller };
}

const pressFind = () => act(() => {
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, bubbles: true, cancelable: true }));
});

function type(text: string) {
  fireEvent.change(screen.getByRole('textbox'), { target: { value: text } });
  act(() => {
    vi.advanceTimersByTime(QUERY_DELAY);
  });
}

describe('ChatFindBar', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    Element.prototype.scrollIntoView = vi.fn();
  });

  afterEach(() => {
    cleanup();
    document.body.innerHTML = '';
    vi.useRealTimers();
  });

  it('stays out of the way until Ctrl+F, then takes the focus', () => {
    setup();
    expect(screen.queryByRole('textbox')).toBeNull();
    pressFind();
    expect(screen.getByRole('textbox')).toHaveFocus();
    expect(isChatFindOpen()).toBe(true);
  });

  it('keeps the keyboard from a card that comes up only while the focus is in it', () => {
    setup();
    pressFind();
    expect(keyboardIsBusyElsewhere(null)).toBe(true);
    // The user goes on in the chat and leaves the bar open; Escape is still the bar's.
    act(() => screen.getByRole('textbox').blur());
    expect(keyboardIsBusyElsewhere(null)).toBe(false);
    expect(isEscapeLayerOpen()).toBe(true);
  });

  it('takes the key away from the browser', () => {
    setup();
    const event = new KeyboardEvent('keydown', { key: 'F', ctrlKey: true, bubbles: true, cancelable: true });
    act(() => {
      window.dispatchEvent(event);
    });
    expect(event.defaultPrevented).toBe(true);
  });

  it('counts the matches and walks them with Enter and Shift+Enter, wrapping at both ends', () => {
    setup();
    pressFind();
    type('beta');
    const count = () => screen.getByRole('status').textContent;
    expect(count()).toBe('1 of 3');
    const input = screen.getByRole('textbox');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(count()).toBe('2 of 3');
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(count()).toBe('1 of 3');
    fireEvent.keyDown(input, { key: 'Enter', shiftKey: true });
    expect(count()).toBe('3 of 3');
  });

  it('walks the matches with F3 and Shift+F3 and with the buttons', () => {
    setup();
    pressFind();
    type('beta');
    const count = () => screen.getByRole('status').textContent;
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'F3', bubbles: true, cancelable: true }));
    });
    expect(count()).toBe('2 of 3');
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'F3', shiftKey: true, bubbles: true, cancelable: true }));
    });
    expect(count()).toBe('1 of 3');
    fireEvent.click(screen.getByRole('button', { name: 'Next match' }));
    expect(count()).toBe('2 of 3');
    fireEvent.click(screen.getByRole('button', { name: 'Previous match' }));
    expect(count()).toBe('1 of 3');
  });

  it('says when nothing matches and turns the arrows off', () => {
    setup();
    pressFind();
    type('nothing like this');
    expect(screen.getByRole('status').textContent).toBe('No results');
    expect(screen.getByRole('button', { name: 'Next match' })).toBeDisabled();
  });

  it('starts over on a new query and shows no count with an empty one', () => {
    setup();
    pressFind();
    type('beta');
    fireEvent.keyDown(screen.getByRole('textbox'), { key: 'Enter' });
    type('alpha');
    expect(screen.getByRole('status').textContent).toBe('1 of 1');
    type('');
    expect(screen.getByRole('status').textContent).toBe('');
  });

  it('closes with Esc and gives the focus back, without leaving anything behind', () => {
    const { onClosed } = setup();
    pressFind();
    type('beta');
    act(() => {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    });
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(onClosed).toHaveBeenCalledTimes(1);
    expect(isChatFindOpen()).toBe(false);
  });

  it('leaves Ctrl+F alone in the terminal, where it is the shell\'s', () => {
    setup();
    const panel = document.createElement('div');
    panel.setAttribute('data-terminal-panel', '');
    const inside = document.createElement('textarea');
    panel.append(inside);
    document.body.append(panel);
    expect(isTerminalTarget(inside)).toBe(true);
    const event = new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, bubbles: true, cancelable: true });
    act(() => {
      inside.dispatchEvent(event);
    });
    expect(document.querySelector('[data-chat-find-bar]')).toBeNull();
    expect(event.defaultPrevented).toBe(false);
  });

  it('leaves the keys to a dialog that is open over the chat', () => {
    setup();
    const dialog = document.createElement('div');
    dialog.setAttribute('role', 'dialog');
    document.body.append(dialog);
    pressFind();
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('searches again when a reply streams in under an open bar', async () => {
    const { scroller } = setup();
    pressFind();
    type('beta');
    const paragraph = document.createElement('p');
    paragraph.textContent = 'beta again';
    await act(async () => {
      scroller.append(paragraph);
      await Promise.resolve();
      vi.advanceTimersByTime(600);
    });
    expect(screen.getByRole('status').textContent).toBe('1 of 4');
  });
});
