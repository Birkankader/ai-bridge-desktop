import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { RailModeSwitch, knownChatDir, lastCodePlace, rememberChatDir, rememberCodePlace } from '../RailModeSwitch';

beforeEach(() => window.localStorage.clear());
afterEach(cleanup);

describe('the rail mode switch', () => {
  it('marks the mode the window is in and asks for the other on a click', () => {
    const onChat = vi.fn();
    const onCode = vi.fn();
    render(<RailModeSwitch chatMode={false} onChat={onChat} onCode={onCode} />);
    expect(screen.getByRole('tab', { name: 'Code' }).getAttribute('aria-selected')).toBe('true');
    expect(screen.getByRole('tab', { name: 'Chat' }).getAttribute('aria-selected')).toBe('false');
    fireEvent.click(screen.getByRole('tab', { name: 'Chat' }));
    expect(onChat).toHaveBeenCalledTimes(1);
    expect(onCode).not.toHaveBeenCalled();
  });

  it('remembers where each side was, and brings back only a chat page', () => {
    expect(knownChatDir()).toBeNull();
    rememberChatDir('C:/Users/me/AI Bridge Chats');
    expect(knownChatDir()).toBe('C:/Users/me/AI Bridge Chats');

    expect(lastCodePlace('w1')).toBeNull();
    rememberCodePlace('w1', '/sessions/abc?workingDir=D%3A%2Fcode%2Fapp');
    expect(lastCodePlace('w1')).toBe('/sessions/abc?workingDir=D%3A%2Fcode%2Fapp');
    // Another window has its own place, and a stored string that is no chat page is not followed.
    expect(lastCodePlace('w2')).toBeNull();
    rememberCodePlace('w2', 'https://example.com/');
    expect(lastCodePlace('w2')).toBeNull();
    rememberCodePlace('w2', '/settings/model?workingDir=x');
    expect(lastCodePlace('w2')).toBeNull();
  });
});
