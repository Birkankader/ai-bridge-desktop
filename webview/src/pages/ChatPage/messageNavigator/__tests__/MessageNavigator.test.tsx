import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createRef } from 'react';
import { act, render, screen, fireEvent } from '@testing-library/react';
import { MessageNavigator } from '../MessageNavigator';
import { LoadedMessageType } from '../../../../dto/common';
import type { LoadedMessageDto } from '../../../../types';
import { SettingKey } from '@/types/settings';

const mockSettings: Record<string, unknown> = {};
const mockSession = { currentSessionId: 'session-1' as string | null };
const mockNavigate = vi.fn();

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: mockSettings }), useSettingsOrNull: () => ({ settings: mockSettings }) }));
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

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function readingFixture(count: number, missing = new Set<number>()) {
  const scroll = document.createElement('div');
  document.body.appendChild(scroll);
  Object.defineProperty(scroll, 'clientHeight', { configurable: true, value: 100 });
  Object.defineProperty(scroll, 'scrollHeight', { configurable: true, value: count * 100 });
  const top = vi.fn((index: number) => ({ top: index * 100 - scroll.scrollTop } as DOMRect));
  for (let index = 0; index < count; index++) {
    if (missing.has(index)) continue;
    const element = document.createElement('div');
    element.dataset.messageUuid = `u-${index}`;
    element.getBoundingClientRect = () => top(index);
    scroll.appendChild(element);
  }
  const query = vi.spyOn(scroll, 'querySelector');
  const queryAll = vi.spyOn(scroll, 'querySelectorAll');
  const frames = new Map<number, FrameRequestCallback>();
  let nextFrame = 0;
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    frames.set(++nextFrame, callback);
    return nextFrame;
  });
  vi.stubGlobal('cancelAnimationFrame', (id: number) => frames.delete(id));
  const flush = () => act(() => {
    const callbacks = [...frames.values()];
    frames.clear();
    callbacks.forEach(callback => callback(0));
  });
  const ref = { current: scroll };
  const messages = Array.from({ length: count }, (_, index) => typed(`u-${index}`, `send ${index}`));
  const view = render(<MessageNavigator messages={messages} scrollContainerRef={ref} />);
  const active = () => view.container.querySelector('[aria-current="true"]')?.getAttribute('data-send-uuid');
  return { ...view, scroll, ref, messages, query, queryAll, top, frames, flush, active };
}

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

  it('tracks the reading line with bounded geometry reads and no per-send DOM search', () => {
    const fixture = readingFixture(1024);
    fixture.top.mockClear();
    fixture.scroll.scrollTop = 90020;
    fireEvent.scroll(fixture.scroll);
    fireEvent.scroll(fixture.scroll);
    expect(fixture.frames.size).toBe(1);
    fixture.flush();
    expect(fixture.active()).toBe('u-900');
    expect(fixture.top.mock.calls.length).toBeLessThanOrEqual(11);
    expect(fixture.query).not.toHaveBeenCalled();
    expect(fixture.queryAll).toHaveBeenCalledTimes(1);

    fixture.scroll.scrollTop = 102300;
    fixture.top.mockClear();
    fireEvent.scroll(fixture.scroll);
    fixture.flush();
    expect(fixture.active()).toBe('u-1023');
    expect(fixture.top).not.toHaveBeenCalled();
  });

  it('skips absent anchors and reads current geometry after a reply changes height', () => {
    const fixture = readingFixture(8, new Set([3]));
    fixture.scroll.scrollTop = 280;
    fireEvent.scroll(fixture.scroll);
    fixture.flush();
    expect(fixture.active()).toBe('u-2');

    fixture.top.mockImplementation(index => ({ top: index * 100 - fixture.scroll.scrollTop - 100 } as DOMRect));
    fireEvent(window, new Event('resize'));
    fixture.flush();
    expect(fixture.active()).toBe('u-4');
  });

  it('rebuilds anchors when history changes and cancels pending work on unmount', () => {
    const fixture = readingFixture(8);
    const replacement = document.createElement('div');
    replacement.dataset.messageUuid = 'replacement';
    replacement.getBoundingClientRect = () => ({ top: 0 } as DOMRect);
    fixture.scroll.replaceChildren(replacement);
    fixture.rerender(<MessageNavigator messages={[typed('missing', 'older'), typed('replacement', 'current')]} scrollContainerRef={fixture.ref} />);
    expect(fixture.active()).toBe('replacement');
    expect(fixture.queryAll).toHaveBeenCalledTimes(2);
    fireEvent.scroll(fixture.scroll);
    expect(fixture.frames.size).toBe(1);
    fixture.unmount();
    expect(fixture.frames.size).toBe(0);
  });
});
