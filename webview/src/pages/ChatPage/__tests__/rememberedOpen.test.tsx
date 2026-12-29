import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render } from '@testing-library/react';
import type { ReactNode } from 'react';
import { OpenStateChatContext, recallOpen, rememberOpen, resetRememberedOpenForTests } from '../rememberedOpen';
import { StepGroup } from '../StepGroup';
import { CHAT_FIND_REVEAL_EVENT } from '../find/findInTranscript';
import type { StepRunSummary } from '../groupStepRuns';

const summary = {
  read: new Set(['a.ts']),
  searched: 0,
  edited: new Set(),
  commands: 0,
  other: 0,
  count: 1,
  failed: 0,
  status: 'completed',
} as unknown as StepRunSummary;

function group(chat: string | null, entryId: string | undefined = 'first-entry', body: ReactNode = <span>row</span>) {
  return render(
    <OpenStateChatContext.Provider value={chat}>
      <StepGroup summary={summary} entryId={entryId}>{body}</StepGroup>
    </OpenStateChatContext.Provider>,
  );
}

const details = (view: ReturnType<typeof render>) => view.container.querySelector('details')!;
const toggle = (view: ReturnType<typeof render>) => fireEvent.click(view.container.querySelector('summary')!);

describe('what the reader opened', () => {
  beforeEach(() => {
    localStorage.clear();
    resetRememberedOpenForTests();
    vi.useFakeTimers();
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it('a step group is as the reader left it after leaving the chat and coming back', () => {
    const first = group('chat-1');
    expect(details(first).open).toBe(false);
    toggle(first);
    expect(details(first).open).toBe(true);
    first.unmount();

    expect(details(group('chat-1')).open).toBe(true);
    cleanup();
    // Folding it again is a choice too, and it is kept the same way.
    const again = group('chat-1');
    toggle(again);
    again.unmount();
    expect(details(group('chat-1')).open).toBe(false);
  });

  it('is kept per chat', () => {
    const first = group('chat-1');
    toggle(first);
    first.unmount();
    expect(details(group('chat-2')).open).toBe(false);
  });

  it('survives a restart through the stored copy', () => {
    rememberOpen('chat-1', 'tool-1', true);
    act(() => {
      vi.advanceTimersByTime(400);
    });
    resetRememberedOpenForTests();
    expect(recallOpen('chat-1', 'tool-1')).toBe(true);
    expect(recallOpen('chat-1', 'tool-2')).toBeNull();
  });

  it('a chat with no id yet remembers nothing', () => {
    rememberOpen(null, 'tool-1', true);
    expect(recallOpen(null, 'tool-1')).toBeNull();
    const view = group(null);
    toggle(view);
    expect(details(view).open).toBe(true);
    view.unmount();
    expect(details(group(null)).open).toBe(false);
  });

  it('an unreadable store means every card follows its default', () => {
    localStorage.setItem('aibridge:chat-open-state', '{not json');
    resetRememberedOpenForTests();
    expect(recallOpen('chat-1', 'tool-1')).toBeNull();
  });

  it('keeps the newest chats when there are too many', () => {
    for (let index = 0; index < 60; index++) rememberOpen(`chat-${index}`, 'tool', true);
    expect(recallOpen('chat-0', 'tool')).toBeNull();
    expect(recallOpen('chat-59', 'tool')).toBe(true);
  });

  it('find in chat opens a closed group and that counts as the reader\'s', () => {
    const view = group('chat-1', 'first-entry', <span id="inside">row</span>);
    act(() => {
      view.container.querySelector('#inside')!.dispatchEvent(new CustomEvent(CHAT_FIND_REVEAL_EVENT, { bubbles: true }));
    });
    expect(details(view).open).toBe(true);
    view.unmount();
    expect(details(group('chat-1')).open).toBe(true);
  });
});
