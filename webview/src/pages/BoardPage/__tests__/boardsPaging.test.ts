import { describe, expect, it, vi } from 'vitest';
import { MessageType, type JiraBoardsAnswer } from '@/shared';
import { loadAllBoards, MAX_BOARD_PAGES } from '../useBoard';

const board = (id: number) => ({ id, name: `Board ${id}`, location: { projectKey: 'P' } });
const page = (from: number, count: number, extra: Partial<JiraBoardsAnswer['boards']> = {}): JiraBoardsAnswer => ({
  boards: { values: Array.from({ length: count }, (_, i) => board(from + i)), startAt: from, maxResults: 50, ...extra },
});

describe('loadAllBoards', () => {
  it('asks for the next page until Jira says the last one came', async () => {
    const send = vi.fn(async (_type: MessageType, payload: Record<string, unknown>) => {
      const startAt = payload.startAt as number;
      return startAt === 0 ? page(0, 50, { isLast: false }) : startAt === 50 ? page(50, 50, { isLast: false }) : page(100, 7, { isLast: true });
    });
    const answer = await loadAllBoards(send, '');
    expect(send.mock.calls.map(call => call[1])).toEqual([{ startAt: 0 }, { startAt: 50 }, { startAt: 100 }]);
    expect(send.mock.calls.every(call => call[0] === MessageType.GET_JIRA_BOARDS)).toBe(true);
    expect(answer.boards.values).toHaveLength(107);
    expect(answer.boards.values[106]).toEqual(board(106));
    expect(answer.boards.isLast).toBe(true);
  });

  it('passes the name on every page and stops at total when isLast is missing', async () => {
    const send = vi.fn(async (_type: MessageType, payload: Record<string, unknown>) =>
      (payload.startAt === 0 ? page(0, 50, { total: 60 }) : page(50, 10, { total: 60 })));
    const answer = await loadAllBoards(send, 'KAS');
    expect(send.mock.calls.map(call => call[1])).toEqual([{ name: 'KAS', startAt: 0 }, { name: 'KAS', startAt: 50 }]);
    expect(answer.boards.values).toHaveLength(60);
  });

  it('stops at an empty page and at the page limit', async () => {
    const empty = vi.fn(async () => page(0, 0, { isLast: false }));
    expect((await loadAllBoards(empty, '')).boards.values).toEqual([]);
    expect(empty).toHaveBeenCalledTimes(1);

    const endless = vi.fn(async (_type: MessageType, payload: Record<string, unknown>) =>
      page(payload.startAt as number, 50, { isLast: false }));
    const answer = await loadAllBoards(endless, '');
    expect(endless).toHaveBeenCalledTimes(MAX_BOARD_PAGES);
    expect(answer.boards.values).toHaveLength(MAX_BOARD_PAGES * 50);
    expect(answer.boards.isLast).toBe(false);
  });
});
