import { act, cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { ChatInputFocusProvider, useChatInputFocus } from '../ChatInputFocusContext';

let focus: ReturnType<typeof useChatInputFocus>;

function Composer({ draft }: { draft: string }) {
  focus = useChatInputFocus();
  return <div ref={focus.textareaRef} role="textbox" aria-label="Message" tabIndex={0}>{draft}</div>;
}

const show = (draft: string, card = true) => render(
  <ChatInputFocusProvider>
    {card && <button type="button" data-card-focus>Allow once</button>}
    <Composer draft={draft} />
  </ChatInputFocusProvider>,
);

afterEach(cleanup);

describe('ChatInputFocusContext: what had the keyboard is gone', () => {
  it('gives it to the card that waits while nothing is written in the composer', () => {
    show(' ');
    act(() => focus.takeKeyboard());
    expect(screen.getByRole('button', { name: 'Allow once' })).toHaveFocus();
  });

  it('gives it to the composer while something is written there, and says so', () => {
    show('Half a sentence');
    expect(focus.toWaitingCard()).toBe(false);
    expect(document.body).toHaveFocus();
    act(() => focus.takeKeyboard());
    expect(screen.getByRole('textbox', { name: 'Message' })).toHaveFocus();
  });

  it('gives it to the composer when no card waits', () => {
    show('', false);
    act(() => focus.takeKeyboard());
    expect(screen.getByRole('textbox', { name: 'Message' })).toHaveFocus();
  });
});
