import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { PermissionBanner } from '../PermissionBanner';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { setRemoteContentHidden } from '@/api/bridge/remoteContent';

const mockStop = vi.fn();
vi.mock('../../../contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ stop: mockStop }),
}));

// The project the conversation is in: the card shows a file's directory relative to it.
let workingDirectory: string | null = null;
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (workingDirectory ? { workingDirectory } : null),
}));

// What opening the review resolves to. The panel does not choose the surface —
// one hook does, for every entry point — so here it stands in as "a review was
// opened".
const openDiffReview = vi.fn(async (toolUseId: string) => {
  void toolUseId;
  return { kind: 'opened' } as const;
});
vi.mock('../../../hooks/useOpenDiffReview', () => ({
  useOpenDiffReview: () => openDiffReview,
}));

// Opening the review unprompted is the auto-open hook's own business, and it has
// its own tests. Stubbed here so these cases stay about the panel — but recorded,
// because the panel is what tells it which request to open.
const autoOpen = vi.fn();
vi.mock('../../../hooks/useAutoOpenDiffReview', () => ({
  useAutoOpenDiffReview: (toolUseId: string | undefined) => autoOpen(toolUseId),
}));

const mockPermission: PendingPermission = {
  controlRequestId: 'ctrl-1',
  toolName: 'Bash',
  toolUseId: 'tool-1',
  input: { command: 'ls' },
  riskLevel: 'high',
  description: 'Execute: ls',
};

describe('on a device that does not see file contents', () => {
  it('says before the answers that what is written is hidden, and still takes an answer', () => {
    setRemoteContentHidden(true);
    try {
      const approve = vi.fn();
      const { container } = render(<PermissionBanner permission={mockPermission}
        onApprove={approve} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
      expect(container.querySelector('[data-contents-hidden]')?.textContent).toMatch(/hidden on this device/);
      fireEvent.click(screen.getAllByRole('button', { name: /yes/i })[0]);
      expect(approve).toHaveBeenCalled();
    } finally {
      setRemoteContentHidden(false);
    }
  });
});

describe('hidden characters on the approval card', () => {
  const hidden = 'rm -rf x‮txt.exe​';
  const hasRaw = (element: Element) => /[\u200B\u202E]/.test(element.textContent ?? '');

  it('warns and writes them out in a shell command, leaving the answer alone', () => {
    const approve = vi.fn();
    const { container } = render(<PermissionBanner permission={{ ...mockPermission, input: { command: hidden } }}
      onApprove={approve} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('alert').textContent).toContain('U+200B, U+202E');
    expect(container.querySelectorAll('[data-hidden-char]')).toHaveLength(2);
    expect(container.textContent).toContain('rm -rf x\\u202Etxt.exe\\u200B');
    expect(hasRaw(container)).toBe(false);
  });

  it('writes them out in a built-in command, its paths and its details, and offers no rule', () => {
    const { container } = render(<PermissionBanner permission={{ ...mockPermission, runId: 'run', toolName: 'run_command', input: { command: hidden },
      nativePreview: { tool: 'run_command', command: hidden, rulePrefix: 'rm​', shell: 'pwsh', cwd: '/p' } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(container.querySelector('pre [data-hidden-char]')).not.toBeNull();
    expect(hasRaw(container)).toBe(false);
    expect(screen.queryByRole('button', { name: /starting with/i })).toBeNull();
  });

  it('names a file with one in the title, not only in the preview', () => {
    const { container } = render(<PermissionBanner permission={{ ...mockPermission, toolName: 'Write', input: { file_path: '/p/a‮b.txt' } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('alert').textContent).toContain('U+202E');
    expect(container.textContent).toContain('a\\u202Eb.txt');
    expect(hasRaw(container)).toBe(false);
  });

  it('says nothing about an ordinary command', () => {
    const { container } = render(<PermissionBanner permission={mockPermission}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(container.querySelector('[data-hidden-char]')).toBeNull();
    expect(container.querySelector('[data-approval-fixed]')).toBeNull();
  });

  it('does not flag the content of a file edit, which is reviewed as a diff', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'run', toolName: 'edit_file', input: { path: 'a.txt' },
      nativePreview: { tool: 'edit_file', path: 'a.txt', before: '﻿old', after: '﻿new' } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

function openCommandOptions() {
  fireEvent.click(screen.getByRole('button', { name: 'Other permission options' }));
}

describe('the memory card', () => {
  const card = (extra: Record<string, unknown> = {}): PendingPermission => ({ ...mockPermission, runId: 'native-run', toolName: 'set_memory',
    input: { key: 'tone', text: 'Be brief.' }, nativePreview: { tool: 'set_memory', key: 'tone', text: 'Be brief.', before: 'Be verbose.',
      entries: 2, bytes: 40, askReason: 'memory', ...extra } });
  const draw = (permission: PendingPermission) => render(
    <PermissionBanner permission={permission} onApprove={vi.fn()} onApproveForSession={vi.fn()} onApproveEveryChat={vi.fn()} onDeny={vi.fn()} />);

  it('shows the key, the new and the old text, the warning and the size, and why Bypass permissions asks too', () => {
    const { container } = draw(card());
    expect(screen.getByText('Save this to memory?')).toBeInTheDocument();
    expect(screen.getByText(/^Name: .?tone.?$/)).toBeInTheDocument();
    expect(container.querySelector('[data-memory-text]')).toHaveTextContent('Be brief.');
    expect(screen.getByText('Replaces:')).toBeInTheDocument();
    expect(container.querySelector('[data-memory-before]')).toHaveTextContent('Be verbose.');
    expect(screen.getByText(/Every new built-in chat will receive this/)).toBeInTheDocument();
    expect(screen.getByText('Memory after this: entries 2, bytes 40')).toBeInTheDocument();
    expect(container.querySelector('[data-ask-reason]')).toHaveTextContent('Memory reaches every new chat, so it is asked in Bypass permissions too.');
  });

  it('writes hidden characters out in the text and offers only Allow once and Deny', () => {
    const { container } = draw(card({ text: 'ok\u200B\u202E', before: null }));
    expect(container.querySelector('[data-memory-text] [data-hidden-char]')).not.toBeNull();
    expect(/[\u200B\u202E]/.test(container.textContent ?? '')).toBe(false);
    expect(screen.queryByText('Replaces:')).toBeNull();
    const names = screen.getAllByRole('button').map(button => button.textContent ?? '');
    expect(names.some(name => /Allow once/.test(name))).toBe(true);
    expect(names.some(name => /for this chat|in every chat/.test(name))).toBe(false);
    expect(names.some(name => /Deny/.test(name))).toBe(true);
  });

  it('says where a save goes: every chat, or the memory of the named projects, with no size for a project', () => {
    const everyChat = draw(card({ scope: 'global', folders: [], type: 'rule' }));
    expect(everyChat.container.querySelector('[data-memory-where]')).toHaveTextContent('Where: every chat · Rule');
    expect(screen.getByText(/Every new built-in chat will receive this/)).toBeInTheDocument();
    expect(screen.getByText('Memory after this: entries 2, bytes 40')).toBeInTheDocument();
    everyChat.unmount();

    const project = draw(card({ scope: 'project', folders: ['acme-j', 'acme-j-advent'], type: 'lesson', entries: null, bytes: null }));
    expect(project.container.querySelector('[data-memory-where]')).toHaveTextContent(/^Where: the memory of .?acme-j.?, .?acme-j-advent.? · Note$/);
    expect(screen.getByText(/Later chats in this project will receive this/)).toBeInTheDocument();
    expect(screen.queryByText(/Every new built-in chat will receive this/)).toBeNull();
    expect(screen.queryByText(/Memory after this/)).toBeNull();
    project.unmount();

    // A card recorded before scopes existed says nothing about where.
    expect(draw(card()).container.querySelector('[data-memory-where]')).toBeNull();
  });

  it('says when the folder shares another project\'s memory, naming it and the first path', () => {
    const { container } = draw(card({
      scope: 'project', folders: ['acme-copy'], type: 'rule', entries: null, bytes: null,
      sharedWith: { name: 'acme', paths: ['/work/acme', '/work/acme-copy'] },
    }));
    const shared = container.querySelector('[data-memory-shared]');
    expect(shared).toHaveTextContent('This folder shares memory with \u2068acme\u2069 (\u2068/work/acme\u2069).');
    expect(shared?.textContent).not.toContain('/work/acme-copy');

    const own = draw(card({ scope: 'project', folders: ['acme'], type: 'rule', entries: null, bytes: null }));
    expect(own.container.querySelector('[data-memory-shared]')).toBeNull();

    const unknown = draw(card({
      scope: 'project', folders: ['acme-copy'], type: 'rule', entries: null, bytes: null,
      sharedWith: { name: null, paths: [] },
    }));
    expect(unknown.container.querySelector('[data-memory-shared]'))
      .toHaveTextContent('This folder names another project\'s remote, so it may share that project\'s memory.');
  });

  it('asks to remove an entry and shows the text going away', () => {
    const { container } = draw({ ...card(), toolName: 'delete_memory', input: { key: 'tone' },
      nativePreview: { tool: 'delete_memory', key: 'tone', text: null, before: 'Be verbose.', entries: 1, bytes: 10 } });
    expect(screen.getByText('Remove this from memory?')).toBeInTheDocument();
    expect(screen.getByText('Removes:')).toBeInTheDocument();
    expect(container.querySelector('[data-memory-before]')).toHaveTextContent('Be verbose.');
    expect(container.querySelector('[data-memory-text]')).toBeNull();
  });
});

describe('tool approval modes on a native card', () => {
  const mcp = (extra: Record<string, unknown> = {}): PendingPermission => ({ ...mockPermission, runId: 'native-run', toolName: 'mcp_hash',
    input: {}, nativePreview: { tool: 'mcp', serverId: 's', serverName: 'Service', originalToolName: 'update_record', modelToolName: 'mcp_hash',
      transport: 'http', endpointOrCommand: 'https://example.test/mcp', configRevision: 'r', arguments: {}, catalogueRevision: 'c', ...extra } });
  const callbacks = () => ({ approve: vi.fn(), session: vi.fn(), everyChat: vi.fn(), deny: vi.fn() });
  const draw = (permission: PendingPermission, c: ReturnType<typeof callbacks>, inChildChat = false) => render(
    <PermissionBanner permission={permission} inChildChat={inChildChat} onApprove={c.approve} onApproveForSession={c.session}
      onApproveEveryChat={c.everyChat} onDeny={c.deny} />);

  it('offers "in every chat" after "for this chat" when the default card can keep the tool', () => {
    const c = callbacks();
    draw(mcp({ mayAllowEveryChat: true }), c);
    const names = screen.getAllByRole('button').map(b => b.textContent ?? '');
    const once = names.findIndex(n => /Allow once/.test(n));
    const chat = names.findIndex(n => /Allow this tool for this chat/.test(n));
    const every = names.findIndex(n => /Allow this tool in every chat/.test(n));
    const deny = names.findIndex(n => /Deny/.test(n));
    expect(once).toBeGreaterThanOrEqual(0);
    expect(once < chat && chat < every && every < deny).toBe(true);
    fireEvent.click(screen.getByRole('button', { name: /Allow this tool in every chat/ }));
    expect(c.everyChat).toHaveBeenCalledOnce();
    expect(c.approve).not.toHaveBeenCalled();
    expect(c.session).not.toHaveBeenCalled();
  });

  it('offers nothing to keep when the card does not say it can', () => {
    draw(mcp(), callbacks());
    expect(screen.queryByRole('button', { name: /in every chat/ })).toBeNull();
    expect(screen.queryByText(/Your settings ask/)).toBeNull();
  });

  it('names the host, the resource or the search provider on the every-chat answer', () => {
    const web = (extra: Record<string, unknown>): PendingPermission => ({ ...mockPermission, runId: 'native-run', toolName: 'web_fetch',
      input: {}, nativePreview: { tool: 'web_fetch', url: 'https://example.com/a', host: 'example.com', ...extra } });
    const { unmount } = draw(web({ mayAllowEveryChat: true }), callbacks());
    expect(screen.getByRole('button', { name: /Allow example\.com in every chat/ })).toBeInTheDocument();
    unmount();
    const search: PendingPermission = { ...mockPermission, runId: 'native-run', toolName: 'web_search', input: {},
      nativePreview: { tool: 'web_search', query: 'q', provider: 'Exa', providerId: 'exa', hasKey: false, mayAllowEveryChat: true } };
    draw(search, callbacks());
    expect(screen.getByRole('button', { name: /Allow web search with Exa in every chat/ })).toBeInTheDocument();
  });

  it('ask every time: no chat option, and a hint says why', () => {
    const c = callbacks();
    draw(mcp({ approvalMode: 'ask' }), c);
    expect(screen.getByText('Your settings ask for this every time.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /for this chat/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /in every chat/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Allow once/ }));
    expect(c.approve).toHaveBeenCalledOnce();
  });

  it('once per chat: the one allow button remembers the chat, with no separate "once"', () => {
    const c = callbacks();
    draw(mcp({ approvalMode: 'chat' }), c);
    expect(screen.getByText('Your settings ask for this once per chat.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Allow once/ })).toBeNull();
    // The number keys follow the buttons: 1 allows, 2 denies.
    expect(screen.getByRole('button', { name: /^1.*Allow this tool for this chat/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^2.*Deny/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Allow this tool for this chat/ }));
    expect(c.session).toHaveBeenCalledOnce();
    expect(c.approve).not.toHaveBeenCalled();
  });

  it('once, then always: the allow button keeps it from now on', () => {
    const c = callbacks();
    draw(mcp({ approvalMode: 'always', mayAllowEveryChat: true }), c);
    expect(screen.getByText('Your settings ask for this once, then never again.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Allow once/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Allow from now on/ }));
    expect(c.everyChat).toHaveBeenCalledOnce();
    expect(c.approve).not.toHaveBeenCalled();
  });

  it('a card that cannot keep anything reads once-then-always as once per chat', () => {
    // A delegated child never saves, so its card carries no mayAllowEveryChat.
    const c = callbacks();
    draw(mcp({ approvalMode: 'always' }), c, true);
    expect(screen.queryByRole('button', { name: /Allow from now on/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Allow for this task/ }));
    expect(c.session).toHaveBeenCalledOnce();
  });

  it('never offers "in every chat" in a child chat, whatever the card says', () => {
    draw(mcp({ mayAllowEveryChat: true }), callbacks(), true);
    expect(screen.queryByRole('button', { name: /in every chat/ })).toBeNull();
  });
});

describe('native approval review', () => {
  it('shows exact MCP identity, schema and effects with once, session and deny choices', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'mcp_hash', input: { path: ['remote', 'resource'] },
      nativePreview: { tool: 'mcp', serverId: 'server-id', serverName: 'Service', originalToolName: 'update_record', modelToolName: 'mcp_hash',
        transport: 'http', endpointOrCommand: 'https://example.test/mcp', configRevision: 'revision-exact', protocolVersion: '2025-11-25',
        arguments: { record: 'exact-id' }, inputSchema: { type: 'object', properties: { record: { type: 'string' } } }, inputSchemaSha256: 'schema-hash',
        catalogueRevision: 'catalogue-exact', sideEffects: 'unknown', checkpointCoverage: false } }}
      onApprove={approve} onApproveForSession={session} onDeny={deny} />);
    expect(screen.getByText('Allow Service › update_record?')).toBeInTheDocument();
    expect(screen.getByText(/This call may affect external systems/)).toBeInTheDocument();
    expect(screen.getByText('Original input schema')).toBeInTheDocument();
    expect(screen.getAllByText(/"record": "exact-id"/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/schema-hash/).length).toBeGreaterThan(0);
    expect(screen.getByRole('button', { name: /^2.*Allow this tool for this chat/ })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Allow once/ }));
    expect(approve).toHaveBeenCalledOnce(); expect(session).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Allow this tool for this chat/ }));
    expect(session).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole('button', { name: /Deny/ }));
    expect(deny).toHaveBeenCalledOnce();
  });
  it('names a native command in plain words and scopes its durable answer to this chat', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<ChatHarnessContext.Provider value="native">
      <PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'run_command',
        input: { command: 'node test.js' },
        nativePreview: { tool: 'run_command', shell: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe', cwd: 'C:\\work', command: 'node test.js', timeoutMs: 120000, sandbox: 'unavailable' } }}
        onApprove={approve} onApproveForSession={session} onDeny={deny} />
    </ChatHarnessContext.Provider>);
    // The question is about the command, not about a tool with an identifier name.
    expect(screen.getByRole('heading', { name: 'Run this command?' })).toBeInTheDocument();
    expect(screen.getByText(/2 min/)).toBeInTheDocument();
    // The long-path prefix is gone from what the reader sees.
    expect(screen.queryByText(/\\\\\?\\/)).toBeNull();
    expect(screen.queryByRole('button', { name: /Allow this exact command for this chat/ })).toBeNull();
    openCommandOptions();
    // The session grant is exactly this command, for this chat — not "always".
    expect(screen.getByRole('button', { name: /Allow this exact command for this chat/ })).toBeInTheDocument();
    expect(screen.queryByText(/Always allow/)).toBeNull();
    expect(screen.getByPlaceholderText('Tell AI Bridge what to do instead')).toBeInTheDocument();
  });
  it('says what a Jira change sends and where, and keeps a delete to one answer at a time', () => {
    const change = (preview: Record<string, unknown>): PendingPermission => ({ ...mockPermission, runId: 'native-run',
      toolName: String(preview.action), input: preview.arguments as Record<string, unknown>,
      nativePreview: { tool: 'atlassian', product: 'Jira', server: 'gojira.example', ...preview } });
    const { unmount } = render(<PermissionBanner permission={change({ action: 'jira_create_issue', operation: 'create',
      target: 'PRJ', everyTime: false, arguments: { projectKey: 'PRJ', issueType: 'Bug', summary: 'Login fails' } })}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('heading', { name: 'Create in Jira: PRJ?' })).toBeInTheDocument();
    expect(screen.getByText(/sent to gojira\.example as you/)).toBeInTheDocument();
    expect(screen.getAllByText(/Login fails/).length).toBeGreaterThan(0);
    expect(screen.getByRole('button', { name: /Allow this Jira change for this chat/ })).toBeInTheDocument();
    unmount();
    render(<PermissionBanner permission={change({ action: 'jira_delete_issue', operation: 'delete',
      target: 'PRJ-7', everyTime: true, arguments: { key: 'PRJ-7' } })}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('heading', { name: 'Delete in Jira: PRJ-7?' })).toBeInTheDocument();
    expect(screen.getByText('A change of this kind is asked every time.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /for this chat/ })).toBeNull();
    expect(screen.getByRole('button', { name: /Allow once/ })).toBeInTheDocument();
  });
  it('names the provider the query leaves for and says whether a key is used', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'web_search',
      input: { query: 'latest rust release' },
      nativePreview: { tool: 'web_search', query: 'latest rust release', provider: 'Exa', providerId: 'exa', hasKey: false } }}
      onApprove={approve} onApproveForSession={session} onDeny={deny} />);
    // What leaves the machine, in full: the query, and the provider by name.
    expect(screen.getByRole('heading', { name: 'Search the web? This query will be sent to Exa.' })).toBeInTheDocument();
    expect(screen.getByText('latest rust release')).toBeInTheDocument();
    expect(screen.getByText(/shared free tier/)).toBeInTheDocument();
    expect(screen.getByText(/untrusted web content/)).toBeInTheDocument();
    // The durable answer is bound to this provider; switching provider asks again.
    expect(screen.getByRole('button', { name: /Allow web search with Exa for this chat/ })).toBeInTheDocument();
    // A search offers no command prefix rule.
    expect(screen.queryByText(/Always allow commands starting/)).toBeNull();
  });
  it('names every service a search may reach, the keys it uses and the options the model chose', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'web_search',
      input: { query: 'rust 1.90 release', date: 'w', country: 'tr', news: true },
      nativePreview: { tool: 'web_search', query: 'rust 1.90 release', date: 'w', country: 'tr', news: true,
        provider: 'Serper', providerId: 'serper', fallback: 'Exa', fallbackId: 'exa', hasKey: true,
        scraper: 'firecrawl', reranker: 'cohere', readsPages: true,
        services: [
          { id: 'serper', name: 'Serper', hasKey: true },
          { id: 'exa', name: 'Exa', hasKey: false },
          { id: 'firecrawl', name: 'Firecrawl', hasKey: true },
          { id: 'cohere', name: 'Cohere', hasKey: true },
        ] } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('heading', {
      name: 'Search the web? This query will be sent to Serper, and to Exa if needed.',
    })).toBeInTheDocument();
    expect(screen.getByText('Past week · Country: TR · News too')).toBeInTheDocument();
    expect(screen.getByText('Searches with Serper, then Exa if it fails or finds nothing.')).toBeInTheDocument();
    expect(screen.getByText('Firecrawl then reads the top result pages.')).toBeInTheDocument();
    expect(screen.getByText('Cohere ranks the passages read.')).toBeInTheDocument();
    expect(screen.getByText('Keys used: Serper, Firecrawl, Cohere.')).toBeInTheDocument();
    // The fallback has no key, so its free tier is named too.
    expect(screen.getByText("No key: this search uses Exa's shared free tier, which has limits.")).toBeInTheDocument();
  });
  it('names every free service an automatic search may reach, on one line', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'web_search',
      input: { query: 'sum of primes' },
      nativePreview: { tool: 'web_search', query: 'sum of primes', provider: 'Parallel', providerId: 'parallel',
        providerIds: ['parallel', 'exa', 'tinyfish', 'firecrawl', 'tavily'], fallback: 'Exa, TinyFish, Firecrawl, Tavily', fallbackId: 'exa',
        hasKey: false, scraper: 'builtin', reranker: 'local', readsPages: true,
        services: [
          { id: 'parallel', name: 'Parallel', hasKey: false }, { id: 'exa', name: 'Exa', hasKey: false },
          { id: 'tinyfish', name: 'TinyFish', hasKey: false }, { id: 'firecrawl', name: 'Firecrawl', hasKey: false },
          { id: 'tavily', name: 'Tavily', hasKey: false },
        ] } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByRole('heading', {
      name: 'Search the web? This query will be sent to Parallel, and to Exa, TinyFish, Firecrawl, Tavily if needed.',
    })).toBeInTheDocument();
    expect(screen.getByText('No key: Parallel, Exa, TinyFish, Firecrawl, Tavily are used through their shared free tiers, which have limits.')).toBeInTheDocument();
    // The lasting answer covers all of them, so it does not name the first one alone.
    expect(screen.getByRole('button', { name: /Allow web search with these services for this chat/ })).toBeInTheDocument();
    expect(screen.queryByText(/Allow web search with Parallel/)).toBeNull();
    expect(screen.queryByText(/Keys used/)).toBeNull();
  });
  it('says the pages are read from this computer when the built-in reader is used', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'web_search',
      input: { query: 'tauri updater' },
      nativePreview: { tool: 'web_search', query: 'tauri updater', provider: 'Exa', providerId: 'exa', fallback: null,
        hasKey: true, scraper: 'builtin', reranker: 'local', readsPages: true,
        services: [{ id: 'exa', name: 'Exa', hasKey: true }] } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByText('This computer then reads the top result pages directly.')).toBeInTheDocument();
    expect(screen.getByText('Keys used: Exa.')).toBeInTheDocument();
    expect(screen.queryByText(/shared free tier/)).toBeNull();
    expect(screen.queryByText(/ranks the passages/)).toBeNull();
  });
  it('names a merge of several tasks on the one card that brings it in, and the tasks it came from', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'apply_task_result',
      input: { merge_id: 'm1' },
      nativePreview: { tool: 'apply_task_result', mergeId: 'm1', sourceCwd: 'D:\\project',
        tasks: [{ taskId: 't1', title: 'Write the migration' }, { taskId: 't2', title: 'Rename the layer' }],
        files: [{ path: 'map/style.json', change: 'modified', beforeText: 'old\n', afterText: 'new\n', conflict: null }], textOmitted: false } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByText('Bring the merged result into the project?')).toBeInTheDocument();
    expect(screen.getByText('Merged from: Write the migration, Rename the layer')).toBeInTheDocument();
    expect(screen.getByText(/the merge worktree as it is now/)).toBeInTheDocument();
    expect(screen.getAllByText(/map\/style\.json/).length).toBeGreaterThan(0);
  });
  it('asks for a whole patch once, with the edits grant', () => {
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'apply_patch',
      nativePreview: { tool: 'apply_patch', files: [
        { tool: 'edit_file', path: 'D:\\project\\a.ts', before: 'a', after: 'b', createsFile: false },
        { tool: 'write_file', path: 'D:\\project\\c.ts', before: '', after: 'c', createsFile: true },
      ] } }}
      onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.getByText('Change 2 files?')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Auto-approve all file edits in this chat/ })).toBeInTheDocument();
  });

  it('shows the exact file proposal and offers a session-wide edit grant', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'edit_file',
      nativePreview: { tool: 'edit_file', path: 'D:\\project\\file.ts', before: 'const value = 1;', after: 'const value = 2;', baseHash: 'original' } }}
      onApprove={approve} onApproveForSession={session} onDeny={deny} />);
    // The title names the file, not the tool; the raw name is in the details.
    expect(screen.getAllByText(/file\.ts/).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Allow edit_file\?/)).toBeNull();
    // By the diff row, whose text is cut where the edited line changed (the `1` and the `2` are marked).
    expect(screen.getByRole('option', { name: 'Line 1, removed: const value = 1;' })).toBeInTheDocument();
    expect(screen.getByRole('option', { name: 'Line 1, added: const value = 2;' })).toBeInTheDocument();
    expect(screen.getByText('Technical details')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Allow once/ }));
    expect(approve).toHaveBeenCalledOnce(); expect(session).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: /Auto-approve all file edits in this chat/ }));
    expect(session).toHaveBeenCalledOnce();
  });
});

beforeEach(() => {
  mockStop.mockClear();
  openDiffReview.mockClear();
  autoOpen.mockClear();
  workingDirectory = null;
});

describe('PermissionBanner', () => {
  let onApprove: ReturnType<typeof vi.fn<() => void>>;
  let onApproveForSession: ReturnType<typeof vi.fn<() => void>>;
  let onDeny: ReturnType<typeof vi.fn<(reason?: string) => void>>;

  beforeEach(() => {
    onApprove = vi.fn<() => void>();
    onApproveForSession = vi.fn<() => void>();
    onDeny = vi.fn<(reason?: string) => void>();
  });

  // Every case here is a Claude Code chat: the banner's wording names the agent,
  // and the clean-install default is now the built-in one. The placeholder is
  // the subject of several cases, so the harness is explicit.
  const banner = () => (
    <ChatHarnessContext.Provider value="claude">
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />
    </ChatHarnessContext.Provider>
  );

  it('renders the permission title', () => {
    render(banner());

    expect(screen.getByText('Run this command?')).toBeInTheDocument();
  });

  it('calls onApprove when option 1 (Yes) is clicked', () => {
    render(banner());

    fireEvent.click(screen.getByText('Yes'));
    expect(onApprove).toHaveBeenCalledTimes(1);
    expect(onDeny).not.toHaveBeenCalled();
  });

  it('calls onApproveForSession when option 2 (session approve) is clicked', () => {
    render(banner());

    openCommandOptions();
    fireEvent.click(screen.getByText('Yes, allow all commands this session'));
    expect(onApproveForSession).toHaveBeenCalledTimes(1);
    expect(onDeny).not.toHaveBeenCalled();
  });

  it('calls onDeny without reason when option 3 (No) is clicked', () => {
    render(banner());

    fireEvent.click(screen.getByText('No'));
    expect(onDeny).toHaveBeenCalledTimes(1);
    // Should be called without a reason argument (or with undefined)
    expect(onDeny).toHaveBeenCalledWith();
  });

  it('calls onDeny with reason text when textarea is submitted via Enter', () => {
    render(banner());

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    const reason = 'Please use a safer approach';

    fireEvent.change(textarea, { target: { value: reason } });
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: false });

    // onDeny must be called with the reason text
    expect(onDeny).toHaveBeenCalledTimes(1);
    expect(onDeny).toHaveBeenCalledWith(reason);
    expect(onApprove).not.toHaveBeenCalled();
    expect(onApproveForSession).not.toHaveBeenCalled();
  });

  it('does not call onDeny when textarea is empty and Enter is pressed', () => {
    render(banner());

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: false });

    expect(onDeny).not.toHaveBeenCalled();
  });

  it('does not submit on Shift+Enter (allows multiline input)', () => {
    render(banner());

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.change(textarea, { target: { value: 'line 1' } });
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: true });

    expect(onDeny).not.toHaveBeenCalled();
  });

  it('trims whitespace from reason before passing to onDeny', () => {
    render(banner());

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.change(textarea, { target: { value: '  use echo instead  ' } });
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: false });

    expect(onDeny).toHaveBeenCalledWith('use echo instead');
  });

  /**
   * Cancelling is "stop what you are doing", not "no to this one file".
   *
   * A denial on its own only answers this request: the turn keeps running, so
   * Claude moves on to the next tool call and writes up the refusal, and the
   * user sees their interruption come back as an answer. Measured in the
   * sandbox IDE. The other two prompt panels already end the turn here.
   */
  it.each([
    ['the hint is clicked', () => fireEvent.click(screen.getByRole('button', { name: 'Esc to cancel' }))],
    ['Escape is pressed', () => fireEvent.keyDown(window, { key: 'Escape' })],
  ])('ends the turn as well as the request when %s', (_label, cancel) => {
    render(banner());

    cancel();

    expect(onDeny).toHaveBeenCalledTimes(1);
    expect(mockStop).toHaveBeenCalledTimes(1);
    // React hands a click handler its MouseEvent, and this deny takes an
    // optional reason — the event landed there, JSON.stringify threw on the
    // circular DOM node, and the message never reached the backend, so the CLI
    // waited forever with the diff still open. Types cannot catch it.
    expect(onDeny.mock.calls[0][0]).toBeUndefined();
  });

  it('answers without ending the turn when an option is chosen or a reason typed', () => {
    // Not "always stop": answering the question is not an interruption.
    render(banner());

    fireEvent.click(screen.getByText('No'));
    expect(mockStop).not.toHaveBeenCalled();

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.change(textarea, { target: { value: 'use echo instead' } });
    fireEvent.keyDown(textarea, { key: 'Enter' });
    expect(onDeny).toHaveBeenCalledWith('use echo instead');
    expect(mockStop).not.toHaveBeenCalled();
  });

  it('calls onDeny (cancel) at least once when Escape is pressed', () => {
    render(banner());

    openCommandOptions();
    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.keyDown(textarea, { key: 'Escape' });

    // onDeny used as onCancel — must be called at least once
    expect(onDeny).toHaveBeenCalled();
    // When called as cancel (Escape), it should NOT be called with a reason string
    const calls = onDeny.mock.calls;
    calls.forEach(call => {
      expect(call[0]).toBeUndefined();
    });
  });

  // The deny box names the agent, and a clean install now starts on the built-in
  // one: both names are pinned, so the wording cannot silently fall back to one.
  it('names a Claude Code chat in the deny placeholder', () => {
    render(banner());
    openCommandOptions();
    expect(screen.getByPlaceholderText('Tell Claude what to do instead')).toBeInTheDocument();
  });

  it('names the built-in agent in the deny placeholder', () => {
    render(
      <ChatHarnessContext.Provider value="native">
        <PermissionBanner
          permission={mockPermission}
          onApprove={onApprove}
          onApproveForSession={onApproveForSession}
          onDeny={onDeny}
        />
      </ChatHarnessContext.Provider>,
    );
    openCommandOptions();
    expect(screen.getByPlaceholderText('Tell AI Bridge what to do instead')).toBeInTheDocument();
  });
});

describe('PermissionBanner — MCP tool humanization', () => {
  function mcpPermission(toolName: string, input: Record<string, unknown> = {}): PendingPermission {
    return {
      controlRequestId: 'ctrl-mcp',
      toolName,
      toolUseId: 'tool-mcp',
      input,
      riskLevel: 'high',
      description: '',
    };
  }

  it('humanizes a JetBrains tool in the title and the session option', () => {
    render(
      <PermissionBanner
        permission={mcpPermission('mcp__idea__create_new_file', { pathInProject: 'README.md' })}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );

    expect(screen.getByText('Allow IntelliJ IDEA: Create new file?')).toBeInTheDocument();
    expect(screen.getByText(/Yes, allow all .*Create new file.* this session/)).toBeInTheDocument();
  });

  it('falls back to "Server [tool]" for non-JetBrains MCP tools', () => {
    render(
      <PermissionBanner
        permission={mcpPermission('mcp__claude_ai_Gmail__search_threads')}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );

    expect(screen.getByText(/Allow .*\[search_threads]\?/)).toBeInTheDocument();
  });

  it('does not crash when an MCP tool sends a non-string `path` (xdebug value path)', () => {
    // Regression: `path: ["greeter","name"]` used to hit basename().split() and
    // crash the whole chat. The MCP branch must never treat `path` as a string.
    expect(() =>
      render(
        <PermissionBanner
          permission={mcpPermission('mcp__idea__xdebug_get_value_by_path', {
            sessionId: 'App',
            path: ['greeter', 'name'],
          })}
          onApprove={vi.fn()}
          onApproveForSession={vi.fn()}
          onDeny={vi.fn()}
        />,
      ),
    ).not.toThrow();
    expect(screen.getByText('Allow IntelliJ IDEA: Debugger: inspect value?')).toBeInTheDocument();
  });
});

const writePermission: PendingPermission = {
  controlRequestId: 'ctrl-1',
  toolName: 'Write',
  toolUseId: 'toolu_1',
  input: { file_path: '/tmp/ccg-demo/src/cart.js', content: 'x' },
  riskLevel: 'medium',
  description: 'Write file: /tmp/ccg-demo/src/cart.js',
};

function renderBanner(p: PendingPermission = writePermission) {
  render(
    <PermissionBanner
      permission={p}
      onApprove={vi.fn()}
      onApproveForSession={vi.fn()}
      onDeny={vi.fn()}
    />,
  );
}

describe('PermissionBanner — the card says what it is about', () => {
  it('shows the command a shell tool will run, with the description Claude gave it', () => {
    render(
      <PermissionBanner
        permission={{ ...mockPermission, input: { command: 'bash ./scripts/build.sh wv-test', description: 'Runs the tests' } }}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );
    expect(screen.getByText('Runs the tests')).toBeInTheDocument();
    expect(screen.getByText('bash ./scripts/build.sh wv-test')).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Run this command?' })).toBeInTheDocument();
  });

  it('names a file tool\'s file in the title and says where it lives under it, without repeating the path in a block', () => {
    workingDirectory = '/repo';
    const { container, rerender } = render(
      <PermissionBanner
        permission={{ ...mockPermission, toolName: 'Edit', input: { file_path: '/repo/src/a.ts' } }}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );
    // The title is the file; the line under it is the directory, relative to the project.
    expect(screen.getByRole('button', { name: 'a.ts' })).toBeInTheDocument();
    expect(screen.getByText('src/')).toBeInTheDocument();
    // The whole path is a tooltip, and appears nowhere as text.
    expect(screen.getByRole('button', { name: 'a.ts' })).toHaveAttribute('title', '/repo/src/a.ts');
    expect(screen.getByText('src/')).toHaveAttribute('title', '/repo/src/a.ts');
    expect(screen.queryByText('/repo/src/a.ts')).not.toBeInTheDocument();
    expect(container.querySelector('pre')).toBeNull();

    rerender(
      <PermissionBanner
        permission={{ ...mockPermission, toolName: 'mcp__server__tool', input: { file_path: '/secret' } }}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );
    expect(screen.queryByText('/secret')).not.toBeInTheDocument();
  });

  it('shows a Windows absolute path as the file name and a short directory hint, not three lines of path', () => {
    workingDirectory = 'C:\\Users\\me\\proj';
    const filePath = 'C:\\Users\\me\\AppData\\Local\\Temp\\scratch\\odak-demo\\src\\auth.ts';
    render(
      <PermissionBanner
        permission={{ ...mockPermission, toolName: 'Edit', input: { file_path: filePath } }}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );
    expect(screen.getByRole('button', { name: 'auth.ts' })).toHaveAttribute('title', filePath);
    // Outside the project: the last directories behind an ellipsis.
    expect(screen.getByText('…/odak-demo/src/')).toBeInTheDocument();
    expect(screen.queryByText(filePath)).not.toBeInTheDocument();
  });

  it('shows a file at the top of the project with no directory line', () => {
    workingDirectory = '/repo';
    render(
      <PermissionBanner
        permission={{ ...mockPermission, toolName: 'Write', input: { file_path: '/repo/README.md' } }}
        onApprove={vi.fn()}
        onApproveForSession={vi.fn()}
        onDeny={vi.fn()}
      />,
    );
    expect(screen.getByRole('button', { name: 'README.md' })).toBeInTheDocument();
    expect(screen.queryByText('/')).not.toBeInTheDocument();
    expect(screen.queryByText('./')).not.toBeInTheDocument();
  });
});

describe('PermissionBanner — command prefix rules and per-command network', () => {
  const sandbox = {
    mode: 'windows-appcontainer', network: 'denied',
    readWrite: ['C:\\w'], readExecute: ['C:\\tool'],
    systemRead: 'Windows default', temporary: 'Container profile storage', limits: 'Bounded', gitWorktree: null,
  };
  const nativeCommand = (sandboxValue: unknown = sandbox): PendingPermission => ({
    ...mockPermission,
    runId: 'native-run',
    toolName: 'run_command',
    input: { command: 'cargo test --release' },
    nativePreview: {
      tool: 'run_command', shell: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
      cwd: 'C:\\w', command: 'cargo test --release', timeoutMs: 120000,
      sandbox: sandboxValue, rulePrefix: 'cargo test',
    },
  });

  it('offers the proposed prefix, lets it be edited, and sends the chosen scope', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    const withRule = vi.fn();
    render(<PermissionBanner permission={nativeCommand()} onApprove={approve}
      onApproveForSession={session} onDeny={deny} onApproveWithRule={withRule} />);
    fireEvent.keyDown(window, { key: '2' });
    expect(screen.queryByRole('textbox', { name: 'Command prefix' })).toBeNull();
    expect(withRule).not.toHaveBeenCalled();
    expect(session).not.toHaveBeenCalled();
    openCommandOptions();
    const option = screen.getByRole('button', { name: /Always allow commands starting with/ });
    expect(option.textContent).toContain('cargo test');
    fireEvent.click(option);
    const input = screen.getByRole('textbox', { name: 'Command prefix' });
    expect(input).toHaveValue('cargo test');
    // Opening the editor focuses its prefix, and the editor is outside the scrolling preview.
    expect(input).toHaveFocus();
    const body = document.querySelector('[data-approval-body]');
    expect(body?.contains(document.querySelector('[data-rule-editor]'))).toBe(false);
    fireEvent.change(input, { target: { value: 'cargo' } });
    fireEvent.click(screen.getByRole('radio', { name: 'All chats' }));
    fireEvent.click(screen.getByRole('button', { name: 'Allow prefix' }));
    expect(withRule).toHaveBeenCalledWith('cargo', 'all');
    expect(approve).not.toHaveBeenCalled();
    expect(session).not.toHaveBeenCalled();
  });

  it('hides the answers while the editor is open and Cancel brings them back', () => {
    render(<PermissionBanner permission={nativeCommand()} onApprove={vi.fn()}
      onApproveForSession={vi.fn()} onDeny={vi.fn()} onApproveWithRule={vi.fn()} />);
    openCommandOptions();
    fireEvent.click(screen.getByRole('button', { name: /Always allow commands starting with/ }));
    expect(screen.queryByRole('button', { name: /Allow once/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByRole('button', { name: /Allow once/ })).toBeInTheDocument();
    expect(screen.queryByRole('textbox', { name: 'Command prefix' })).toBeNull();
  });

  it('refuses a prefix with a shell metacharacter before it reaches the core', () => {
    const withRule = vi.fn();
    render(<PermissionBanner permission={nativeCommand()} onApprove={vi.fn()}
      onApproveForSession={vi.fn()} onDeny={vi.fn()} onApproveWithRule={withRule} />);
    openCommandOptions();
    fireEvent.click(screen.getByRole('button', { name: /Always allow commands starting with/ }));
    const input = screen.getByRole('textbox', { name: 'Command prefix' });
    fireEvent.change(input, { target: { value: 'cargo test; rm -rf /' } });
    fireEvent.click(screen.getByRole('button', { name: 'Allow prefix' }));
    expect(withRule).not.toHaveBeenCalled();
    expect(screen.getByRole('alert')).toHaveTextContent(/Plain words only/);
  });

  it('offers network only for a sandboxed Windows command, and sends it with the answer', () => {
    const approve = vi.fn();
    render(<PermissionBanner permission={nativeCommand()} onApprove={approve}
      onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    const checkbox = screen.getByRole('checkbox', { name: /Allow network for this command/ });
    expect(checkbox).not.toBeChecked();
    // The switch is in the card's fixed area, not in the scrolling preview.
    expect(document.querySelector('[data-approval-body]')?.contains(checkbox)).toBe(false);
    openCommandOptions();
    fireEvent.click(checkbox);
    // The sandbox line says network is on for this command.
    expect(screen.getByText(/network allowed for this command/i)).toBeInTheDocument();
    // A rule never carries network, so the rule answer is gone while it is on.
    expect(screen.queryByRole('button', { name: /Always allow commands starting with/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Allow once/ }));
    expect(approve).toHaveBeenCalledWith({ network: true });
  });

  it('shows no network checkbox where commands are not sandboxed', () => {
    render(<PermissionBanner permission={nativeCommand({
      mode: 'unavailable', network: 'not isolated', readWrite: 'the whole file system',
      readExecute: [], systemRead: 'not isolated', temporary: 'the system temporary directory',
    })} onApprove={vi.fn()} onApproveForSession={vi.fn()} onDeny={vi.fn()} />);
    expect(screen.queryByRole('checkbox', { name: /Allow network for this command/ })).toBeNull();
    openCommandOptions();
    expect(screen.getByRole('button', { name: /Always allow commands starting with/ })).toBeInTheDocument();
  });

  it('shows the core\'s refusal inside the open rule editor', () => {
    const permission = nativeCommand();
    const props = { onApprove: vi.fn(), onApproveForSession: vi.fn(), onDeny: vi.fn(), onApproveWithRule: vi.fn() };
    const { rerender } = render(<PermissionBanner permission={permission} {...props} />);
    openCommandOptions();
    fireEvent.click(screen.getByRole('button', { name: /Always allow commands starting with/ }));
    rerender(<PermissionBanner permission={{ ...permission, error: '`python` is a shell, interpreter or launcher.' }} {...props} />);
    const editor = screen.getByRole('alert');
    expect(editor).toHaveTextContent(/shell, interpreter or launcher/);
    // The request is still open: the editor did not close the card or answer for the user.
    expect(screen.getByRole('textbox', { name: 'Command prefix' })).toBeInTheDocument();
  });
});

describe('PermissionBanner — the file name links to the review', () => {
  it('renders the file name as a link and keeps the rest of the title as text', () => {
    renderBanner();

    const link = screen.getByRole('button', { name: 'cart.js' });
    expect(link).toBeInTheDocument();
    // The sentence around it is unchanged — only the name became clickable.
    expect(screen.getByText(/Write to/)).toBeInTheDocument();
  });

  it('opens the review for this request when the name is clicked', () => {
    renderBanner();

    fireEvent.click(screen.getByRole('button', { name: 'cart.js' }));

    // By id: the change lives backend-side, so the click names the request
    // rather than shipping the file through the webview. WHERE it opens is not
    // decided here — see useOpenDiffReview.
    expect(openDiffReview).toHaveBeenCalledWith('toolu_1');
  });

  it('does not answer or interrupt the request', () => {
    // Looking at the change is not deciding about it.
    renderBanner();
    fireEvent.click(screen.getByRole('button', { name: 'cart.js' }));
    expect(mockStop).not.toHaveBeenCalled();
  });

  it('leaves a title with no file name alone', () => {
    // Bash has no file to link to; its title must render as it always did.
    renderBanner({ ...writePermission, toolName: 'Bash', input: { command: 'ls' } });

    expect(screen.getByText('Run this command?')).toBeInTheDocument();
  });

  /*
   * The review also opens on its own. Whether it should is decided inside the
   * hook; what the panel owes it is the request to open.
   */
  it('points the auto-open at this request', () => {
    renderBanner(writePermission);

    expect(autoOpen).toHaveBeenCalledWith(writePermission.toolUseId);
  });
});
