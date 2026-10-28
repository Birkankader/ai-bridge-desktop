import { describe, expect, it } from 'vitest';
import {
  chatProjects,
  filterWorkspaces,
  parseSnapshot,
  parseWorkspace,
  resolveChatWorkspace,
  toChatWorkspace,
  upsertWorkspace,
  visibleWorkspaces,
  withoutWorkspace,
  workspacesContaining,
} from '../workspaceModel';
import type { Workspace } from '../types';

function workspace(over: Partial<Workspace> = {}): Workspace {
  return {
    id: 'w1', name: 'AI Bridge and site', mainProject: 'D:\\ai-bridge', linkedProjects: ['D:\\site'],
    readLinkedClaudeMd: true, createdAt: '2026-10-27T10:00:00Z', hidden: false, ...over,
  };
}

describe('parseWorkspace', () => {
  it('keeps every stored key, including ones it does not know', () => {
    const parsed = parseWorkspace({ ...workspace(), futureKey: { a: 1 } });
    expect(parsed).toEqual({ ...workspace(), futureKey: { a: 1 } });
  });

  it('gives safe defaults without renaming anything', () => {
    expect(parseWorkspace({ id: 'x', mainProject: '/m' })).toEqual({
      id: 'x', name: '', mainProject: '/m', linkedProjects: [], readLinkedClaudeMd: true, createdAt: '', hidden: false,
    });
    expect(parseWorkspace({ id: 'x', mainProject: '/m', readLinkedClaudeMd: false, hidden: true })).toMatchObject({
      readLinkedClaudeMd: false, hidden: true,
    });
  });

  it('refuses what cannot be a workspace', () => {
    expect(parseWorkspace(null)).toBeNull();
    expect(parseWorkspace('x')).toBeNull();
    expect(parseWorkspace({ name: 'no id', mainProject: '/m' })).toBeNull();
    expect(parseWorkspace({ id: 'x' })).toBeNull();
  });
});

describe('parseSnapshot', () => {
  it('reads the GET_WORKSPACES body, hidden workspaces included', () => {
    const snapshot = parseSnapshot({
      workspaces: [workspace(), workspace({ id: 'w2', hidden: true })],
      sessions: { s1: 'w1', s2: 'w2' },
    });
    expect(snapshot.workspaces.map((w) => w.id)).toEqual(['w1', 'w2']);
    expect(snapshot.sessions).toEqual({ s1: 'w1', s2: 'w2' });
  });

  it('tolerates a body of any other shape', () => {
    expect(parseSnapshot(undefined)).toEqual({ workspaces: [], sessions: {} });
    expect(parseSnapshot({ workspaces: 'no', sessions: [1] })).toEqual({ workspaces: [], sessions: {} });
    expect(parseSnapshot({ workspaces: [null, { id: 1 }], sessions: { s: 5, t: 'w' } })).toEqual({ workspaces: [], sessions: { t: 'w' } });
  });
});

describe('the lists never show a hidden workspace', () => {
  const all = [workspace(), workspace({ id: 'w2', name: 'Hidden link', hidden: true }), workspace({ id: 'w3', name: 'Site and postkit' })];

  it('visibleWorkspaces drops hidden ones and keeps the order', () => {
    expect(visibleWorkspaces(all).map((w) => w.id)).toEqual(['w1', 'w3']);
  });

  it('a project\'s workspaces are only the visible ones', () => {
    expect(workspacesContaining(all, 'd:/SITE').map((w) => w.id)).toEqual(['w1', 'w3']);
    expect(workspacesContaining(all, 'D:\\ai-bridge').map((w) => w.id)).toEqual(['w1', 'w3']);
    expect(workspacesContaining(all, 'D:\\nowhere')).toEqual([]);
  });

  it('the Projects page search matches a name, a project name or a path', () => {
    expect(filterWorkspaces(all, 'postkit').map((w) => w.id)).toEqual(['w3']);
    expect(filterWorkspaces(all, 'AI-BRIDGE').map((w) => w.id)).toEqual(['w1', 'w2', 'w3']);
    expect(filterWorkspaces(all, '  ')).toHaveLength(3);
    expect(filterWorkspaces(all, 'zzz')).toEqual([]);
  });
});

describe('changing the list', () => {
  it('upsertWorkspace replaces in place or appends', () => {
    const list = [workspace(), workspace({ id: 'w2' })];
    expect(upsertWorkspace(list, workspace({ name: 'Renamed' })).map((w) => w.name)).toEqual(['Renamed', 'AI Bridge and site']);
    expect(upsertWorkspace(list, workspace({ id: 'w9' })).map((w) => w.id)).toEqual(['w1', 'w2', 'w9']);
  });

  it('withoutWorkspace takes the workspace and its chats out of the map', () => {
    const next = withoutWorkspace(
      { workspaces: [workspace(), workspace({ id: 'w2' })], sessions: { a: 'w1', b: 'w2', c: 'w1' } },
      'w1',
    );
    expect(next.workspaces.map((w) => w.id)).toEqual(['w2']);
    expect(next.sessions).toEqual({ b: 'w2' });
  });
});

describe('resolveChatWorkspace', () => {
  const visible = workspace();
  const hidden = workspace({ id: 'w2', hidden: true, linkedProjects: ['D:\\postkit'] });
  const base = { workspaces: [visible, hidden], sessions: { s1: 'w1', s2: 'w2' }, windowWorkspaceId: null };

  it('a chat is in the workspace it is mapped to, hidden ones included', () => {
    expect(resolveChatWorkspace({ ...base, sessionId: 's1' })?.id).toBe('w1');
    expect(resolveChatWorkspace({ ...base, sessionId: 's2' })?.id).toBe('w2');
  });

  it('the chat\'s own mapping wins over the window\'s workspace', () => {
    expect(resolveChatWorkspace({ ...base, sessionId: 's2', windowWorkspaceId: 'w1' })?.id).toBe('w2');
  });

  it('a chat with no mapping yet takes the workspace its window was opened in', () => {
    expect(resolveChatWorkspace({ ...base, sessionId: 'fresh', windowWorkspaceId: 'w1' })?.id).toBe('w1');
    expect(resolveChatWorkspace({ ...base, sessionId: null, windowWorkspaceId: 'w1' })?.id).toBe('w1');
    expect(resolveChatWorkspace({ ...base, sessionId: 'fresh' })).toBeNull();
  });

  it('a new chat that just linked a project is in the workspace the link made', () => {
    expect(resolveChatWorkspace({ ...base, sessionId: null, newChatWorkspaceId: 'w2' })?.id).toBe('w2');
    // ...but a chat that has an id is decided by the map, not by that memory.
    expect(resolveChatWorkspace({ ...base, sessionId: 'fresh', newChatWorkspaceId: 'w2' })).toBeNull();
  });

  it('knows nothing of a workspace that is not in the list', () => {
    expect(resolveChatWorkspace({ ...base, sessionId: null, windowWorkspaceId: 'gone' })).toBeNull();
  });
});

describe('chatProjects', () => {
  it('is the workspace\'s projects, or the one project the chat runs in, or nothing', () => {
    expect(chatProjects(toChatWorkspace(workspace()), '/ignored').map((p) => p.name)).toEqual(['ai-bridge', 'site']);
    expect(chatProjects(null, 'D:\\solo').map((p) => [p.name, p.isMain])).toEqual([['solo', true]]);
    expect(chatProjects(null, null)).toEqual([]);
  });
});
