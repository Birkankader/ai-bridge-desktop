import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

let panel = 'main';
vi.mock('@/api/bridge/resolvePanelId', () => ({ resolvePanelId: () => panel }));

import {
  MAX_OPEN_CHATS, adoptOpenChats, closeChats, moveChat, noteWorking, openChats, resetOpenChats, retitleChats, showChat,
} from '../openChats';

const chat = (id: string, title = id) => ({ id, title, workingDir: 'D:/app', href: `/sessions/${id}?workingDir=D%3A%2Fapp` });
const ids = () => openChats().map((tab) => tab.id);

function withLocks(alive: string[]) {
  vi.stubGlobal('navigator', Object.assign(Object.create(navigator), {
    locks: { request: vi.fn(() => new Promise(() => {})), query: async () => ({ held: alive.map((name) => ({ name: `aibridge:window:${name}` })) }) },
  }));
}

beforeEach(() => {
  panel = 'main';
  localStorage.clear();
  resetOpenChats();
});
afterEach(() => { vi.unstubAllGlobals(); vi.useRealTimers(); });

describe('the chats a window has open', () => {
  it('are in the order they were opened in, and are there again after a restart', () => {
    showChat(chat('a'));
    showChat(chat('b'));
    showChat(chat('a', 'A new title'));
    expect(ids()).toEqual(['a', 'b']);
    resetOpenChats();
    expect(openChats()[0]).toMatchObject({ id: 'a', title: 'A new title' });
    expect(ids()).toEqual(['a', 'b']);
  });

  it('keep a title they had while the list has not named the chat yet', () => {
    showChat(chat('a', 'Known'));
    showChat(chat('b'));
    showChat(chat('a', ''));
    expect(openChats()[0].title).toBe('Known');
    retitleChats((id) => (id === 'b' ? 'Renamed' : undefined));
    expect(openChats()[1].title).toBe('Renamed');
  });

  it('make room for a new one by the one on screen longest ago', () => {
    vi.useFakeTimers();
    for (let index = 0; index <= MAX_OPEN_CHATS; index += 1) {
      vi.setSystemTime(1000 + index);
      showChat(chat(`c${index}`));
      if (index === 5) { vi.setSystemTime(1500); showChat(chat('c0')); vi.setSystemTime(1005); }
    }
    expect(ids()).toHaveLength(MAX_OPEN_CHATS);
    expect(ids()).toContain('c0');
    expect(ids()).not.toContain('c1');
  });

  it('are closed without a trace of the others', () => {
    showChat(chat('a'));
    showChat(chat('b'));
    closeChats(['a', 'unknown']);
    expect(ids()).toEqual(['b']);
  });

  it('are carried to another place in the row', () => {
    ['a', 'b', 'c'].forEach((id) => showChat(chat(id)));
    moveChat('a', 'c');
    expect(ids()).toEqual(['b', 'c', 'a']);
    moveChat('a', 'b');
    moveChat('a', 'unknown');
    expect(ids()).toEqual(['a', 'b', 'c']);
  });

  it('note a turn that ended while another chat was on screen, and only then', () => {
    showChat(chat('a'));
    showChat(chat('b'));
    noteWorking(new Set(['a', 'b']), 'b');
    noteWorking(new Set(), 'b');
    expect(openChats()[0].finishedAt).toBeTypeOf('number');
    expect(openChats()[1].finishedAt).toBeUndefined();
  });

  it('survive a store that holds nonsense', () => {
    localStorage.setItem('aibridge:openChats:main', '{"tabs":[{"id":1},{"id":"x","href":"https://elsewhere"}]}');
    expect(openChats()).toEqual([]);
    resetOpenChats();
    localStorage.setItem('aibridge:openChats:main', 'not json');
    expect(openChats()).toEqual([]);
  });
});

describe('a window that comes back under a new label', () => {
  const leave = (label: string, ...opened: string[]) => {
    panel = label;
    resetOpenChats();
    opened.forEach((id) => showChat(chat(id)));
    resetOpenChats();
  };

  it('takes over the tabs of the window that is gone and showed the same chat', async () => {
    leave('w-old', 'a', 'b');
    leave('w-other', 'c', 'd');
    panel = 'w-new';
    withLocks([]);
    const adopting = adoptOpenChats('b');
    showChat(chat('b'));
    await adopting;
    expect(ids()).toEqual(['a', 'b']);
    expect(localStorage.getItem('aibridge:openChats:w-old')).toBeNull();
    expect(localStorage.getItem('aibridge:openChats:w-other')).not.toBeNull();
  });

  it('leaves the tabs of a window that is open alone', async () => {
    leave('w-old', 'a', 'b');
    panel = 'w-new';
    withLocks(['w-old']);
    const adopting = adoptOpenChats('b');
    showChat(chat('b'));
    await adopting;
    expect(ids()).toEqual(['b']);
  });

  it('keeps its own tabs when it came back under its own label', async () => {
    leave('w-old', 'x', 'b');
    leave('main', 'a', 'b');
    withLocks([]);
    await adoptOpenChats('b');
    expect(ids()).toEqual(['a', 'b']);
  });
});
