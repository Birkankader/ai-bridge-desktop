import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
import { buildProjects } from '@/workspaces/projectTags';
import { MENTION_LIMIT_PER_PROJECT, MENTION_LIMIT_UNLINKED, UNLINKED_PROJECT_CAP } from '@/workspaces/mentionGroups';

const hoisted = vi.hoisted(() => ({
  files: {} as Record<string, Array<{ relativePath: string; type?: string }>>,
  known: { projects: [] as unknown[], favoritePaths: [] as string[], projectMeta: [], homeDir: null, isLoading: false, loadFailed: false },
}));

const send = vi.fn(async (type: string, payload?: { workingDir?: string }) => {
  if (type === MessageType.LIST_PROJECT_FILES) {
    const files = (hoisted.files[payload?.workingDir ?? ''] ?? []).map((file) => ({ type: 'file', ...file }));
    return { requestId: 'r', files };
  }
  return {};
});

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: true, send, subscribe: vi.fn(() => vi.fn()), lastError: null }),
}));
vi.mock('@/hooks/useProjectsList', () => ({ useProjectsList: () => hoisted.known }));

import { useMention, MentionResult, MentionItemType, buildMentionToken, type LinkOutcome } from '../useMention';

const MAIN = 'D:\\Projects\\ai-bridge';
const SITE = 'D:\\Projects\\personel-website';
const POSTKIT = 'D:\\Projects\\postkit';

const known = (name: string, path: string, daysAgo: number) => ({
  name, path, sessionCount: 1, createdAt: '2026-01-01T00:00:00Z',
  lastModified: new Date(Date.UTC(2026, 9, 27) - daysAgo * 86_400_000).toISOString(),
});

const listCalls = () => send.mock.calls.filter(([type]) => type === MessageType.LIST_PROJECT_FILES).map(([, payload]) => payload);

function setup(options: {
  projects?: ReturnType<typeof buildProjects>;
  onLinkProject?: (project: unknown, options: { saveAsWorkspace: boolean }) => Promise<LinkOutcome>;
  value?: string;
} = {}) {
  const onInsertMention = vi.fn();
  const onChange = vi.fn();
  const hook = renderHook(
    (props: { value: string }) =>
      useMention({
        workingDirectory: MAIN,
        value: props.value,
        onChange,
        onInsertMention,
        projects: options.projects,
        onLinkProject: options.onLinkProject as never,
      }),
    { initialProps: { value: options.value ?? '' } },
  );
  return { ...hook, onInsertMention, onChange };
}

/** Type [text] into the composer and let the debounced searches run. */
async function type(hook: ReturnType<typeof setup>, text: string, ms = 600) {
  hook.rerender({ value: text });
  act(() => hook.result.current.detectMention(text, text.length));
  await act(async () => { await vi.advanceTimersByTimeAsync(ms); });
}

beforeEach(() => {
  vi.useFakeTimers();
  send.mockClear();
  hoisted.files = {};
  hoisted.known.projects = [known('ai-bridge', MAIN, 0), known('personel-website', SITE, 2), known('postkit', POSTKIT, 9)];
  hoisted.known.favoritePaths = [];
});
afterEach(() => vi.useRealTimers());

describe('@ in a chat over one project, with nothing to link', () => {
  it('searches the working directory once, exactly as before', async () => {
    hoisted.files = { [MAIN]: [{ relativePath: 'src/App.tsx' }] };
    const hook = setup();
    await type(hook, '@app');
    expect(listCalls()).toEqual([{ query: 'app', workingDir: MAIN, limit: 20 }]);
    expect(hook.result.current.results.map((r) => r.relativePath)).toEqual(['src/App.tsx']);
    expect(hook.result.current.results[0].project).toBeUndefined();
    expect(hook.result.current.groups).toEqual([]);
    expect(hook.result.current.link).toBeNull();
  });
});

describe('@ in a workspace (board 2F)', () => {
  const projects = buildProjects([MAIN, SITE]);

  beforeEach(() => {
    hoisted.files = {
      [MAIN]: [{ relativePath: 'README.md' }, { relativePath: 'backend/projects-store.ts' }],
      [SITE]: [{ relativePath: 'src/data/projects.ts' }],
    };
  });

  it('searches every project of the workspace once and merges the results in the projects\' order', async () => {
    const hook = setup({ projects });
    await type(hook, '@proj');
    expect(listCalls()).toEqual([
      { query: 'proj', workingDir: MAIN, limit: MENTION_LIMIT_PER_PROJECT },
      { query: 'proj', workingDir: SITE, limit: MENTION_LIMIT_PER_PROJECT },
    ]);
    const { results } = hook.result.current;
    expect(results.map((r) => [r.project?.name, r.relativePath])).toEqual([
      ['ai-bridge', 'README.md'],
      ['ai-bridge', 'backend/projects-store.ts'],
      ['personel-website', 'src/data/projects.ts'],
    ]);
  });

  it('groups the results by project, all of them in the chat', async () => {
    const hook = setup({ projects });
    await type(hook, '@proj');
    expect(hook.result.current.groups.map((g) => [g.project.name, g.start, g.count, g.inChat])).toEqual([
      ['ai-bridge', 0, 2, true],
      ['personel-website', 2, 1, true],
    ]);
  });

  it('inserts a main-project file in the relative form it always had', async () => {
    const hook = setup({ projects, value: '' });
    await type(hook, '@proj');
    act(() => hook.result.current.selectResult(1));
    expect(hook.onInsertMention).toHaveBeenCalledWith('@backend/projects-store.ts', expect.any(Number), '@backend/projects-store.ts ');
  });

  it('inserts a linked project\'s file as an absolute path', async () => {
    const hook = setup({ projects });
    await type(hook, '@proj');
    act(() => hook.result.current.selectResult(2));
    expect(hook.onInsertMention).toHaveBeenCalledWith(
      '@D:\\Projects\\personel-website\\src\\data\\projects.ts',
      expect.any(Number),
      '@D:\\Projects\\personel-website\\src\\data\\projects.ts ',
    );
    expect(hook.result.current.isActive).toBe(false);
  });

  it('a project that fails to answer leaves the others\' results', async () => {
    send.mockImplementation(async (_type: string, payload?: { workingDir?: string }) => {
      if (payload?.workingDir === SITE) throw new Error('boom');
      return { requestId: 'r', files: (hoisted.files[payload?.workingDir ?? ''] ?? []).map((file) => ({ type: 'file', ...file })) };
    });
    const hook = setup({ projects });
    await type(hook, '@proj');
    expect(hook.result.current.results.map((r) => r.project?.name)).toEqual(['ai-bridge', 'ai-bridge']);
    send.mockImplementation(async (type: string, payload?: { workingDir?: string }) => {
      if (type === MessageType.LIST_PROJECT_FILES) {
        return { requestId: 'r', files: (hoisted.files[payload?.workingDir ?? ''] ?? []).map((file) => ({ type: 'file', ...file })) };
      }
      return {};
    });
  });

  it('tab does not complete a file of another project: it chooses it', async () => {
    const hook = setup({ projects });
    await type(hook, '@proj');
    act(() => hook.result.current.selectResult(0));
    expect(hook.result.current.isActive).toBe(false);
    await type(hook, '@proj');
    act(() => { hook.result.current.handleKeyDown({ key: 'ArrowDown', preventDefault: vi.fn() } as never); });
    act(() => { hook.result.current.handleKeyDown({ key: 'ArrowDown', preventDefault: vi.fn() } as never); });
    expect(hook.result.current.selectedIndex).toBe(2);
    hook.onInsertMention.mockClear();
    act(() => { hook.result.current.handleKeyDown({ key: 'Tab', preventDefault: vi.fn() } as never); });
    expect(hook.onInsertMention).toHaveBeenCalledWith(expect.stringContaining('personel-website'), expect.any(Number), expect.any(String));
  });
});

describe('@ offers files of projects the chat does not have', () => {
  const linkable = () => vi.fn(async (): Promise<LinkOutcome> => ({ ok: true }));

  beforeEach(() => {
    hoisted.files = {
      [MAIN]: [{ relativePath: 'backend/projects-store.ts' }],
      [SITE]: [{ relativePath: 'src/data/projects.ts' }],
      [POSTKIT]: [{ relativePath: 'src/projects.json' }],
    };
  });

  it('searches the unlinked known projects only once the query has two characters', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@p');
    expect(listCalls().some((call) => call?.workingDir === SITE)).toBe(false);
    await type(hook, '@pr');
    const unlinked = listCalls().filter((call) => call?.workingDir !== MAIN);
    expect(unlinked.map((call) => call?.workingDir).sort()).toEqual([POSTKIT, SITE].sort());
    expect(unlinked.every((call) => (call as { limit: number }).limit === MENTION_LIMIT_UNLINKED)).toBe(true);
    // B1: the core runs no `fileSuggestion` command in a project the chat has not linked.
    expect(unlinked.every((call) => (call as { unlinked?: boolean }).unlinked === true)).toBe(true);
    const own = listCalls().filter((call) => call?.workingDir === MAIN);
    expect(own.every((call) => (call as { unlinked?: boolean }).unlinked === undefined)).toBe(true);
  });

  it('never searches the chat\'s own project as an unlinked one', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    expect(listCalls().filter((call) => call?.workingDir === MAIN)).toHaveLength(1);
  });

  it('puts the chat\'s files first, then a group per unlinked project that is marked as needing a link', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    const { results, groups } = hook.result.current;
    expect(results.map((r) => [r.project?.name, r.requiresLink])).toEqual([
      ['ai-bridge', false],
      ['personel-website', true],
      ['postkit', true],
    ]);
    expect(groups.map((g) => [g.project.name, g.inChat])).toEqual([
      ['ai-bridge', true],
      ['personel-website', false],
      ['postkit', false],
    ]);
  });

  it('colours an offered project as it will be coloured once linked: next after the chat\'s own', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    // Linking one of them makes it the second project; whichever is chosen, that is its colour.
    expect(hook.result.current.groups.map((g) => g.project.colorIndex)).toEqual([0, 1, 1]);
    const [, offered] = hook.result.current.groups.map((g) => g.project);
    expect(buildProjects([MAIN, offered.path])[1].colorIndex).toBe(offered.colorIndex);
  });

  it('...and in a workspace of two projects the offered one will be the third, as the workspace colours it', async () => {
    const own = buildProjects([MAIN, SITE]);
    hoisted.files = { [MAIN]: [{ relativePath: 'projects.md' }], [SITE]: [{ relativePath: 'projects.ts' }], [POSTKIT]: [{ relativePath: 'projects.md' }] };
    const hook = setup({ projects: own, onLinkProject: linkable() });
    await type(hook, '@proj');
    const offered = hook.result.current.groups.map((g) => g.project).filter((project) => project.path === POSTKIT);
    expect(offered).toHaveLength(1);
    expect(offered[0].colorIndex).toBe(2);
    expect(buildProjects([MAIN, SITE, POSTKIT])[2].colorIndex).toBe(offered[0].colorIndex);
  });

  it('keeps that colour through the link: the project in the menu and the project in the workspace agree', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    const before = hook.result.current.groups.find((g) => g.project.path === SITE)!.project.colorIndex;
    const linkedList = buildProjects([MAIN, SITE]);
    expect(linkedList[1].colorIndex).toBe(before);
  });

  it('searches at most the cap, pinned projects first then the most recent', async () => {
    hoisted.known.projects = [
      known('ai-bridge', MAIN, 0),
      ...Array.from({ length: 8 }, (_, i) => known(`p${i}`, `D:\\Projects\\p${i}`, i + 1)),
      known('pinned-old', 'D:\\Projects\\pinned-old', 200),
    ];
    hoisted.known.favoritePaths = ['D:\\Projects\\pinned-old'];
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@pr');
    const searched = listCalls().filter((call) => call?.workingDir !== MAIN).map((call) => call?.workingDir);
    expect(searched).toHaveLength(UNLINKED_PROJECT_CAP);
    expect(searched[0]).toBe('D:\\Projects\\pinned-old');
    expect(searched.slice(1)).toEqual(['D:\\Projects\\p0', 'D:\\Projects\\p1', 'D:\\Projects\\p2', 'D:\\Projects\\p3']);
  });

  it('waits for typing to settle: a burst of keystrokes is one search per project', async () => {
    const hook = setup({ onLinkProject: linkable() });
    hook.rerender({ value: '@pr' });
    for (const text of ['@pr', '@pro', '@proj', '@proje']) {
      act(() => hook.result.current.detectMention(text, text.length));
      await act(async () => { await vi.advanceTimersByTimeAsync(60); });
    }
    await act(async () => { await vi.advanceTimersByTimeAsync(600); });
    expect(listCalls().filter((call) => call?.workingDir === SITE)).toHaveLength(1);
  });

  it('drops the unlinked group when the query shrinks below two characters', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    expect(hook.result.current.results.some((r) => r.requiresLink)).toBe(true);
    await type(hook, '@p');
    expect(hook.result.current.results.some((r) => r.requiresLink)).toBe(false);
  });

  it('holds secondary matches when the local search finishes last', async () => {
    const hook = setup({ onLinkProject: linkable() });
    send.mockImplementationOnce(async () => {
      await new Promise(resolve => setTimeout(resolve, 700));
      return { requestId: 'r', files: [{ type: 'file', relativePath: 'projects.md' }] };
    });
    await type(hook, '@proj', 500);
    expect(listCalls().some(call => call?.workingDir === SITE)).toBe(true);
    expect(hook.result.current.results).toEqual([]);
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(hook.result.current.results[0].relativePath).toBe('projects.md');
    expect(hook.result.current.groups.map(group => group.project.path)).toEqual([MAIN, SITE, POSTKIT]);
    expect(hook.result.current.link).toBeNull();
  });

  it('keeps the same first group and file while secondary results arrive', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj', 200);
    const first = hook.result.current.results[0];
    expect(hook.result.current.groups[0].project.isMain).toBe(true);
    expect(hook.result.current.results).toHaveLength(1);
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(hook.result.current.results.length).toBeGreaterThan(1);
    expect(hook.result.current.results[0].relativePath).toBe(first.relativePath);
    expect(hook.result.current.groups[0].project.isMain).toBe(true);
    expect(hook.result.current.link).toBeNull();
  });

  it('explains linking for the highlighted unlinked project, with the save box on', async () => {
    const hook = setup({ onLinkProject: linkable() });
    await type(hook, '@proj');
    expect(hook.result.current.link).toBeNull();
    act(() => { hook.result.current.highlightResult(1); });
    expect(hook.result.current.link).toMatchObject({ saveAsWorkspace: true, busy: false, error: null });
    expect(hook.result.current.link?.project?.name).toBe('personel-website');
    act(() => { hook.result.current.handleKeyDown({ key: 'ArrowDown', preventDefault: vi.fn() } as never); });
    expect(hook.result.current.link?.project?.name).toBe('postkit');
    expect(hook.result.current.link?.workspaceNames).toEqual(['ai-bridge', 'postkit']);
  });
});

describe('choosing a file of an unlinked project: link, then insert', () => {
  beforeEach(() => {
    hoisted.files = { [MAIN]: [], [SITE]: [{ relativePath: 'src/data/projects.ts' }], [POSTKIT]: [] };
  });

  it('links the project first and inserts its file as an absolute path afterwards', async () => {
    const order: string[] = [];
    const onLinkProject = vi.fn(async (): Promise<LinkOutcome> => { order.push('link'); return { ok: true }; });
    const hook = setup({ onLinkProject });
    hook.onInsertMention.mockImplementation(() => order.push('insert'));
    await type(hook, '@proj');
    expect(hook.result.current.results).toHaveLength(1);

    await act(async () => { hook.result.current.selectResult(0); });

    expect(onLinkProject).toHaveBeenCalledTimes(1);
    expect(onLinkProject).toHaveBeenCalledWith(
      expect.objectContaining({ path: SITE, name: 'personel-website', isMain: false }),
      { saveAsWorkspace: true },
    );
    expect(order).toEqual(['link', 'insert']);
    expect(hook.onInsertMention).toHaveBeenCalledWith(
      '@D:\\Projects\\personel-website\\src\\data\\projects.ts',
      expect.any(Number),
      '@D:\\Projects\\personel-website\\src\\data\\projects.ts ',
    );
    expect(hook.result.current.isActive).toBe(false);
  });

  it('passes the "save as a workspace" choice along', async () => {
    const onLinkProject = vi.fn(async (): Promise<LinkOutcome> => ({ ok: true }));
    const hook = setup({ onLinkProject });
    await type(hook, '@proj');
    act(() => hook.result.current.link?.setSaveAsWorkspace(false));
    expect(hook.result.current.link?.saveAsWorkspace).toBe(false);
    await act(async () => { hook.result.current.selectResult(0); });
    expect(onLinkProject).toHaveBeenCalledWith(expect.anything(), { saveAsWorkspace: false });
  });

  it('Alt+S flips the save box without leaving the composer', async () => {
    const hook = setup({ onLinkProject: vi.fn(async (): Promise<LinkOutcome> => ({ ok: true })) });
    await type(hook, '@proj');
    const preventDefault = vi.fn();
    let handled = false;
    act(() => { handled = hook.result.current.handleKeyDown({ key: 'ß', code: 'KeyS', altKey: true, preventDefault } as never); });
    expect(handled).toBe(true);
    expect(hook.result.current.link?.saveAsWorkspace).toBe(false);
  });

  it('inserts nothing and keeps the menu open, with the reason, when the link fails', async () => {
    const onLinkProject = vi.fn(async (): Promise<LinkOutcome> => ({ ok: false, error: 'Not a folder' }));
    const hook = setup({ onLinkProject });
    await type(hook, '@proj');
    await act(async () => { hook.result.current.selectResult(0); });
    expect(hook.onInsertMention).not.toHaveBeenCalled();
    expect(hook.result.current.isActive).toBe(true);
    expect(hook.result.current.link?.error).toBe('Not a folder');
    expect(hook.result.current.link?.busy).toBe(false);
  });

  it('a second Enter while the link is in flight does not link twice', async () => {
    let finish: (outcome: LinkOutcome) => void = () => {};
    const onLinkProject = vi.fn(() => new Promise<LinkOutcome>((resolve) => { finish = resolve; }));
    const hook = setup({ onLinkProject });
    await type(hook, '@proj');
    act(() => { hook.result.current.selectResult(0); });
    expect(hook.result.current.link?.busy).toBe(true);
    act(() => { hook.result.current.selectResult(0); });
    expect(onLinkProject).toHaveBeenCalledTimes(1);
    await act(async () => { finish({ ok: true }); });
    expect(hook.onInsertMention).toHaveBeenCalledTimes(1);
  });

  it('a file of the chat\'s own project is inserted without linking anything', async () => {
    hoisted.files[MAIN] = [{ relativePath: 'projects.md' }];
    const onLinkProject = vi.fn(async (): Promise<LinkOutcome> => ({ ok: true }));
    const hook = setup({ onLinkProject });
    await type(hook, '@proj');
    await act(async () => { hook.result.current.selectResult(0); });
    expect(onLinkProject).not.toHaveBeenCalled();
    expect(hook.onInsertMention).toHaveBeenCalledWith('@projects.md', expect.any(Number), '@projects.md ');
  });

  it('does not search other projects at all where linking is not available', async () => {
    const hook = setup();
    await type(hook, '@proj');
    expect(listCalls().filter((call) => call?.workingDir !== MAIN)).toEqual([]);
  });
});

// The CLI ends an @ token at whitespace and reads @"..." as one token (validation of R5: a linked
// project under a path with a space was not attached). Linked paths are absolute, so any space
// anywhere in them matters; a relative main-project path can have one too.
describe('@ of a path with a space', () => {
  const SPACED = 'D:\\Documents\\My Projects\\personel website';

  it('inserts a linked project\'s file quoted, the whole absolute path inside the quotes', async () => {
    hoisted.files = { [MAIN]: [{ relativePath: 'README.md' }], [SPACED]: [{ relativePath: 'docs/kurulum.md' }] };
    const hook = setup({ projects: buildProjects([MAIN, SPACED]) });
    await type(hook, '@kurulum');
    const index = hook.result.current.results.findIndex((r) => r.relativePath === 'docs/kurulum.md');
    act(() => hook.result.current.selectResult(index));
    const token = '@"D:\\Documents\\My Projects\\personel website\\docs\\kurulum.md"';
    expect(hook.onInsertMention).toHaveBeenCalledWith(token, expect.any(Number), `${token} `);
  });

  it('inserts a main-project file whose relative path has a space quoted as well', async () => {
    hoisted.files = { [MAIN]: [{ relativePath: 'docs/my notes.md' }], [SITE]: [{ relativePath: 'src/a.ts' }] };
    const hook = setup({ projects: buildProjects([MAIN, SITE]) });
    await type(hook, '@notes');
    act(() => hook.result.current.selectResult(0));
    expect(hook.onInsertMention).toHaveBeenCalledWith('@"docs/my notes.md"', expect.any(Number), '@"docs/my notes.md" ');
  });

  it('links an unlinked project first and then inserts its file quoted', async () => {
    hoisted.known.projects = [known('ai-bridge', MAIN, 0), known('personel website', SPACED, 1)];
    hoisted.files = { [SPACED]: [{ relativePath: 'docs/kurulum.md' }] };
    const onLinkProject = vi.fn(async (): Promise<LinkOutcome> => ({ ok: true }));
    const hook = setup({ onLinkProject });
    await type(hook, '@kurulum');
    const index = hook.result.current.results.findIndex((r) => r.requiresLink);
    await act(async () => { hook.result.current.selectResult(index); });
    expect(onLinkProject).toHaveBeenCalledTimes(1);
    const token = '@"D:\\Documents\\My Projects\\personel website\\docs\\kurulum.md"';
    expect(hook.onInsertMention).toHaveBeenCalledWith(token, expect.any(Number), `${token} `);
  });

  it('writes a folder of a linked project with its separator inside the quotes', () => {
    const [, spaced] = buildProjects([MAIN, SPACED]);
    const folder = new MentionResult({ relativePath: 'docs', type: MentionItemType.Directory }).withProject(spaced);
    expect(buildMentionToken(folder)).toBe('@"D:\\Documents\\My Projects\\personel website\\docs\\"');
  });
});

describe('MentionResult / buildMentionToken', () => {
  it('carries its project and whether choosing it links, and re-tags without changing the file', () => {
    const [main, site] = buildProjects([MAIN, SITE]);
    const base = new MentionResult({ relativePath: 'src/a.ts', type: MentionItemType.File, matchIndices: [0, 1] });
    expect(base.project).toBeUndefined();
    expect(base.requiresLink).toBe(false);
    const tagged = base.withProject(site, true);
    expect(tagged).toMatchObject({ relativePath: 'src/a.ts', matchIndices: [0, 1], requiresLink: true });
    expect(tagged.project).toBe(site);
    expect(buildMentionToken(base.withProject(main))).toBe('@src/a.ts');
    expect(buildMentionToken(tagged)).toBe('@D:\\Projects\\personel-website\\src\\a.ts');
    expect(buildMentionToken(new MentionResult({ relativePath: 'src', type: MentionItemType.Directory }).withProject(site))).toBe(
      '@D:\\Projects\\personel-website\\src\\',
    );
  });
});

