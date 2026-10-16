import { describe, it, expect, vi, beforeEach } from 'vitest';
import { createRef } from 'react';
import { render, screen, fireEvent } from '@testing-library/react';
import { MessageNavigator } from '../MessageNavigator';
import { LoadedMessageType } from '../../../../dto/common';
import type { LoadedMessageDto } from '../../../../types';
import { SettingKey } from '@/types/settings';

const mockSettings: Record<string, unknown> = {};
const mockSession = { currentSessionId: 'session-1' as string | null };
const mockNavigate = vi.fn();

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: mockSettings }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => mockSession }));
vi.mock('../../performance/messageNavigation', () => ({
  requestMessageNavigation: (target: unknown) => mockNavigate(target),
}));

function typed(uuid: string, content: string): LoadedMessageDto {
  return { type: LoadedMessageType.User, uuid, message: { role: 'user', content } } as unknown as LoadedMessageDto;
}

function renderNavigator(messages: LoadedMessageDto[]) {
  const scroll = document.createElement('div');
  document.body.appendChild(scroll);
  const ref = createRef<HTMLDivElement>();
  (ref as { current: HTMLDivElement }).current = scroll;
  return { scroll, ...render(<MessageNavigator messages={messages} scrollContainerRef={ref} />) };
}

const THREE = [typed('u-1', 'first'), typed('u-2', 'second'), typed('u-3', 'third')];

beforeEach(() => {
  for (const key of Object.keys(mockSettings)) delete mockSettings[key];
  mockSession.currentSessionId = 'session-1';
  mockNavigate.mockReset();
  document.body.innerHTML = '';
});

describe('MessageNavigator', () => {
  it('draws one labelled dot per send', () => {
    renderNavigator(THREE);
    const dots = screen.getAllByRole('button');
    expect(dots).toHaveLength(3);
    expect(dots[1].getAttribute('aria-label')).toBe('Message 2: second');
    expect(dots[1].getAttribute('title')).toBe('Message 2: second');
  });

  it('jumps to the send behind the clicked dot', () => {
    renderNavigator(THREE);
    fireEvent.click(screen.getAllByRole('button')[1]);
    expect(mockNavigate).toHaveBeenCalledWith({ sessionId: 'session-1', messageUuid: 'u-2' });
    expect(screen.getAllByRole('button')[1].getAttribute('aria-current')).toBe('true');
  });

  it('stays hidden with a single send, without a session, or when turned off', () => {
    const single = renderNavigator([typed('u-1', 'only')]);
    expect(single.queryAllByRole('button')).toHaveLength(0);
    single.unmount();

    mockSession.currentSessionId = null;
    const noSession = renderNavigator(THREE);
    expect(noSession.queryAllByRole('button')).toHaveLength(0);
    noSession.unmount();

    mockSession.currentSessionId = 'session-1';
    mockSettings[SettingKey.MESSAGE_NAVIGATOR] = false;
    const off = renderNavigator(THREE);
    expect(off.queryAllByRole('button')).toHaveLength(0);
  });

  it('reserves room in the transcript only while it is shown', () => {
    const { scroll, unmount } = renderNavigator(THREE);
    expect(scroll.classList.contains('has-message-navigator')).toBe(true);
    unmount();
    expect(scroll.classList.contains('has-message-navigator')).toBe(false);
  });
});
