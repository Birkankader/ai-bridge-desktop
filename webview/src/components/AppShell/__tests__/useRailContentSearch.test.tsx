import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
// The real one is a new object after every request that failed, with the same functions in it.
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContextOrNull: () => ({ ...bridge }) }));

import { RailTextMatches } from '../RailTextMatches';
import { useRailContentSearch } from '../useRailContentSearch';

const said = (id: number, line = 'the word') => ({
  workingDir: '/p', sessionId: `c${id}`, messageUuid: `m${id}`, sourceMessageUuid: `m${id}`, title: `Chat ${id}`, role: 'user', snippet: line,
});
const page = (from: number, to: number, nextCursor: string | null) => ({
  results: Array.from({ length: to - from }, (_, at) => said(from + at)),
  nextCursor, scannedFiles: 1, totalFiles: 1, skippedEntries: 0, scopeTruncated: false,
});
/** The core: a page by the place it is asked from. */
let pages: Record<string, unknown> = {};
const asked = () => bridge.send.mock.calls.filter(([type]) => type === MessageType.SEARCH_CONVERSATIONS).map(([, payload]) => payload.cursor ?? 'start');
const released = () => bridge.send.mock.calls.filter(([type]) => type === MessageType.CANCEL_CONVERSATION_SEARCH).length;

beforeEach(() => {
  pages = {};
  bridge.send.mockReset();
  bridge.send.mockImplementation((type: MessageType, payload: { cursor?: string }) => {
    if (type !== MessageType.SEARCH_CONVERSATIONS) return Promise.resolve({});
    const answer = pages[payload.cursor ?? 'start'];
    return answer ? Promise.resolve(answer) : Promise.reject(new Error('Search expired; start again'));
  });
});
afterEach(cleanup);

const search = (query = 'word') => renderHook((props: { query: string }) => (
  useRailContentSearch({ query: props.query, workingDir: '/p', enabled: true })
), { initialProps: { query } });

describe('the search inside the chats', () => {
  it('reads to the end when few chats say it, and has no more to show', async () => {
    pages = { start: page(0, 0, 'a'), a: page(0, 4, null) };
    const { result } = search();
    await waitFor(() => expect(result.current.status).toBe('done'));
    expect(result.current.results).toHaveLength(4);
    expect(result.current.more).toBe('none');
    expect(asked()).toEqual(['start', 'a']);
  });

  it('shows thirty chats, says when another one waits, and goes on from there', async () => {
    pages = { start: page(0, 30, 'a'), a: page(25, 40, 'b'), b: page(40, 55, 'c'), c: page(55, 58, null) };
    const { result } = search();
    await waitFor(() => expect(result.current.status).toBe('done'));
    // The page after the thirtieth chat is read to know that there is one more.
    expect(asked()).toEqual(['start', 'a']);
    expect(result.current.results).toHaveLength(30);
    expect(result.current.more).toBe('there');
    expect(released()).toBe(0);

    act(() => result.current.showMore());
    expect(result.current.more).toBe('reading');
    expect(result.current.status).toBe('done');
    await waitFor(() => expect(result.current.more).toBe('none'));
    expect(asked()).toEqual(['start', 'a', 'b', 'c']);
    expect(result.current.results.map(({ sessionId }) => sessionId)).toEqual(Array.from({ length: 58 }, (_, at) => `c${at}`));
  });

  it('stops at thirty when exactly thirty chats say it', async () => {
    pages = { start: page(0, 30, 'a'), a: page(30, 30, null) };
    const { result } = search();
    await waitFor(() => expect(result.current.status).toBe('done'));
    expect(result.current.more).toBe('none');
  });

  it('starts over when the core has let go of its place, and repeats no chat', async () => {
    pages = { start: page(0, 31, 'a') };
    const { result } = search();
    await waitFor(() => expect(result.current.more).toBe('there'));
    pages = { start: page(0, 31, 'b'), b: page(31, 35, null) };
    act(() => result.current.showMore());
    await waitFor(() => expect(result.current.more).toBe('none'));
    expect(asked()).toEqual(['start', 'a', 'start', 'b']);
    expect(result.current.results).toHaveLength(35);
  });

  it('keeps what it found when reading on fails', async () => {
    pages = { start: page(0, 31, 'a') };
    const { result } = search();
    await waitFor(() => expect(result.current.more).toBe('there'));
    pages = {};
    act(() => result.current.showMore());
    await waitFor(() => expect(result.current.more).toBe('none'));
    expect(result.current.results).toHaveLength(31);
  });

  it('gives the place back when the words change or the rail goes, and starts at thirty again', async () => {
    pages = { start: page(0, 31, 'a'), a: page(31, 70, 'b') };
    const { result, rerender, unmount } = search();
    await waitFor(() => expect(result.current.more).toBe('there'));
    act(() => result.current.showMore());
    await waitFor(() => expect(result.current.results).toHaveLength(60));
    expect(result.current.more).toBe('there');
    expect(released()).toBe(0);

    rerender({ query: 'words' });
    expect(released()).toBe(1);
    expect(result.current.results).toHaveLength(0);
    await waitFor(() => expect(result.current.more).toBe('there'));
    expect(result.current.results).toHaveLength(30);
    unmount();
    expect(released()).toBe(2);
  });

  it('of every project keeps what it found when a chat of another one is opened', async () => {
    pages = { start: page(0, 3, null) };
    const { result, rerender } = renderHook((props: { workingDir: string; allProjects: boolean }) => (
      useRailContentSearch({ query: 'word', enabled: true, ...props })
    ), { initialProps: { workingDir: '/p', allProjects: true } });
    await waitFor(() => expect(result.current.results).toHaveLength(3));
    rerender({ workingDir: '/other', allProjects: true });
    expect(result.current.results).toHaveLength(3);
    expect(asked()).toHaveLength(1);

    // Inside one project the folder is what is searched.
    rerender({ workingDir: '/other', allProjects: false });
    expect(result.current.results).toHaveLength(0);
    await waitFor(() => expect(asked()).toHaveLength(2));
    expect(bridge.send.mock.lastCall?.[1]).toMatchObject({ workingDir: '/other', allProjects: false });
  });
});

describe('the chats that say the words', () => {
  it('end with a way to the next ones, where the keyboard goes on', () => {
    const onMore = vi.fn();
    const draw = (count: number, more: 'none' | 'there' | 'reading') => (
      <RailTextMatches matches={page(0, count, null).results} reading={false} more={more} onMore={onMore} onOpen={vi.fn()} onLost={vi.fn()} />
    );
    const { rerender } = render(draw(2, 'there'));
    fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(onMore).toHaveBeenCalledTimes(1);

    rerender(draw(2, 'reading'));
    const waiting = screen.getByRole('button', { name: 'Searching…' });
    expect(waiting).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(waiting);
    expect(onMore).toHaveBeenCalledTimes(1);

    rerender(draw(4, 'none'));
    expect(screen.getByRole('button', { name: /Chat 2/ })).toHaveFocus();
    expect(screen.queryByRole('button', { name: 'Show more' })).not.toBeInTheDocument();
  });

  it('take the keyboard only from their own button, and give it to the last one when there was no more', () => {
    const draw = (count: number, more: 'none' | 'there' | 'reading') => (
      <>
        <input aria-label="Search" />
        <RailTextMatches matches={page(0, count, null).results} reading={false} more={more} onMore={vi.fn()} onOpen={vi.fn()} onLost={vi.fn()} />
      </>
    );
    const { rerender } = render(draw(2, 'there'));
    const press = () => {
      const button = screen.getByRole('button', { name: 'Show more' });
      button.focus();
      fireEvent.click(button);
      rerender(draw(screen.getAllByRole('button', { name: /^Chat/ }).length, 'reading'));
    };
    press();
    screen.getByRole('textbox', { name: 'Search' }).focus();
    rerender(draw(4, 'there'));
    expect(screen.getByRole('textbox', { name: 'Search' })).toHaveFocus();

    press();
    rerender(draw(4, 'none'));
    expect(screen.getByRole('button', { name: /Chat 3/ })).toHaveFocus();
  });

  it('read on by themselves while every chat that came is listed by its title already', async () => {
    pages = { start: page(0, 40, 'a'), a: page(40, 80, 'b'), b: page(80, 125, 'c'), c: page(125, 126, null) };
    function Rail() {
      const content = useRailContentSearch({ query: 'word', workingDir: '/p', enabled: true });
      const matches = content.results.filter(({ sessionId }) => Number(sessionId.slice(1)) >= 75);
      if (matches.length === 0 && content.more === 'none') return <p>Nothing inside the chats</p>;
      return <RailTextMatches matches={matches} reading={false} more={content.more} onMore={content.showMore} onOpen={vi.fn()} onLost={vi.fn()} />;
    }
    render(<Rail />);
    // The first two steps bring sixty chats and none to show; the third brings fifteen.
    await waitFor(() => expect(screen.getAllByRole('button', { name: /^Chat/ })).toHaveLength(15));
    expect(screen.getByRole('button', { name: 'Show more' })).toBeInTheDocument();
    // Nobody asked for more, so nobody's focus moves.
    expect(document.body).toHaveFocus();
  });

  it('stop reading on by themselves after three times, and go on each time they are asked', () => {
    const onMore = vi.fn();
    const draw = (count: number, more: 'none' | 'there' | 'reading') => (
      <RailTextMatches matches={page(0, count, null).results} reading={false} more={more} onMore={onMore} onOpen={vi.fn()} onLost={vi.fn()} />
    );
    const { rerender } = render(draw(0, 'there'));
    // Every chat that comes has the word in its title, so there is never one to show here.
    const readAll = () => {
      for (let step = 0; step < 12; step += 1) {
        rerender(draw(0, 'reading'));
        rerender(draw(0, 'there'));
      }
    };
    readAll();
    expect(onMore).toHaveBeenCalledTimes(3);
    const button = screen.getByRole('button', { name: 'Show more' });
    button.focus();
    fireEvent.click(button);
    expect(onMore).toHaveBeenCalledTimes(4);
    readAll();
    expect(onMore).toHaveBeenCalledTimes(7);
    expect(button).toHaveFocus();
  });

  it('keep the keyboard of someone who came to their button while it was reading by itself', () => {
    const onLost = vi.fn();
    const draw = (count: number, more: 'none' | 'there' | 'reading') => (
      <RailTextMatches matches={page(0, count, null).results} reading={false} more={more} onMore={vi.fn()} onOpen={vi.fn()} onLost={onLost} />
    );
    const { rerender, unmount } = render(draw(0, 'reading'));
    act(() => screen.getByRole('button', { name: 'Searching…' }).focus());
    rerender(draw(2, 'none'));
    expect(screen.getByRole('button', { name: /Chat 0/ })).toHaveFocus();
    expect(onLost).not.toHaveBeenCalled();

    // With the last of them gone, whoever draws the list says where the keyboard goes on.
    unmount();
    expect(onLost).toHaveBeenCalledTimes(1);
    cleanup();
    render(draw(2, 'none')).unmount();
    expect(onLost).toHaveBeenCalledTimes(1);
  });
});
