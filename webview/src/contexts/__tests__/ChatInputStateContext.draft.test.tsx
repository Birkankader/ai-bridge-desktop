import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { draftKeyOf } from '@/utils/chatDraft';
import { ChatInputStateProvider, useChatInputState } from '../ChatInputStateContext';

const session = vi.hoisted(() => ({
  current: {
    currentSessionId: null as string | null,
    workingDirectory: '/work' as string | null,
    isNewlyCreatedSession: (id: string) => id.startsWith('new-'),
  },
}));
vi.mock('../SessionContext', () => ({ useSessionContext: () => session.current }));

const wrapper = ({ children }: { children: ReactNode }) => <ChatInputStateProvider>{children}</ChatInputStateProvider>;
const newChat = draftKeyOf(null, '/work');

function composer() {
  return renderHook(() => useChatInputState(), { wrapper });
}

beforeEach(() => {
  localStorage.clear();
  session.current.currentSessionId = null;
  session.current.workingDirectory = '/work';
});

describe('the text of a draft', () => {
  it('is kept for a new chat, per folder, before it has an id', () => {
    const { result } = composer();
    act(() => result.current.setInput('a thought'));
    expect(localStorage.getItem(newChat)).toBe('a thought');
    expect(draftKeyOf(null, '/other')).not.toBe(newChat);
    act(() => result.current.setInput(''));
    expect(localStorage.getItem(newChat)).toBeNull();
  });

  it('does not clear a saved draft on the way in', () => {
    localStorage.setItem(newChat, 'kept');
    composer();
    expect(localStorage.getItem(newChat)).toBe('kept');
  });

  it('does not write the last chat\'s text into the next chat\'s draft', () => {
    session.current.currentSessionId = 'a';
    localStorage.setItem(draftKeyOf('b', '/work'), 'draft of b');
    const view = composer();
    act(() => view.result.current.setInput('draft of a'));
    session.current.currentSessionId = 'b';
    view.rerender();
    expect(localStorage.getItem(draftKeyOf('b', '/work'))).toBe('draft of b');
    expect(localStorage.getItem(draftKeyOf('a', '/work'))).toBe('draft of a');
  });

  it('moves to the chat when the first send gives it an id, and the send then clears it', () => {
    const view = composer();
    act(() => view.result.current.setInput('first message'));
    session.current.currentSessionId = 'new-1';
    view.rerender();
    expect(localStorage.getItem(newChat)).toBeNull();
    expect(localStorage.getItem(draftKeyOf('new-1', '/work'))).toBe('first message');
    act(() => view.result.current.setInput(''));
    expect(localStorage.getItem(draftKeyOf('new-1', '/work'))).toBeNull();
  });

  it('stays with the new chat when the user only opens another chat', () => {
    const view = composer();
    act(() => view.result.current.setInput('later'));
    session.current.currentSessionId = 'existing';
    view.rerender();
    expect(localStorage.getItem(newChat)).toBe('later');
  });
});
