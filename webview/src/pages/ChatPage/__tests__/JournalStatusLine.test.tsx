import { act, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { JournalStatusLine } from '../JournalStatusLine';

const { handlers, session, subscribe } = vi.hoisted(() => {
  const handlers = new Map<string, (message: { payload?: unknown }) => void>();
  return {
    handlers,
    session: { id: 'this-chat' },
    subscribe: (type: string, handler: (message: { payload?: unknown }) => void) => {
      handlers.set(type, handler);
      return () => { handlers.delete(type); };
    },
  };
});
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ subscribe }),
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: session.id }),
}));

function push(payload: Record<string, unknown>) {
  act(() => handlers.get(MessageType.NATIVE_JOURNAL_STATUS)?.({ payload }));
}

beforeEach(() => handlers.clear());

describe('JournalStatusLine', () => {
  it('shows while the journal waits for the disk and goes away when it stops', () => {
    render(<JournalStatusLine />);
    expect(screen.queryByRole('status')).toBeNull();
    push({ sessionId: 'this-chat', holding: true, records: 12, message: 'disk full' });
    expect(screen.getByRole('status')).toHaveTextContent('disk full');
    expect(screen.getByRole('status')).toHaveTextContent('12 records wait in memory');
    push({ sessionId: 'this-chat', holding: false });
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('says so when the chat stopped with records still waiting, until the core says otherwise', () => {
    render(<JournalStatusLine />);
    push({ sessionId: 'this-chat', holding: true, records: 4, message: 'disk full', stopped: true });
    expect(screen.getByRole('status')).toHaveTextContent('stopped while the disk was refusing');
    expect(screen.getByRole('status')).toHaveTextContent('4 records were not saved yet');
    push({ sessionId: 'this-chat', holding: false });
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('does not show another chat\'s journal', () => {
    render(<JournalStatusLine />);
    push({ sessionId: 'another-chat', holding: true, records: 3, message: 'disk full' });
    expect(screen.queryByRole('status')).toBeNull();
  });
});
