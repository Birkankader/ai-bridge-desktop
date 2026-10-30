import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { PermissionBanner } from '../PermissionBanner';
import type { PendingPermission } from '../../../hooks/usePendingPermissions';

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

describe('native approval review', () => {
  it('shows exact MCP identity, schema and effects with once, session and deny choices', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'mcp_hash', input: { path: ['remote', 'resource'] },
      nativePreview: { tool: 'mcp', serverId: 'server-id', serverName: 'Service', originalToolName: 'update_record', modelToolName: 'mcp_hash',
        transport: 'http', endpointOrCommand: 'https://example.test/mcp', configRevision: 'revision-exact', protocolVersion: '2025-11-25',
        arguments: { record: 'exact-id' }, inputSchema: { type: 'object', properties: { record: { type: 'string' } } }, inputSchemaSha256: 'schema-hash',
        catalogueRevision: 'catalogue-exact', sideEffects: 'unknown', checkpointCoverage: false } }}
      onApprove={approve} onApproveForSession={session} onDeny={deny} />);
    expect(screen.getByText('Allow Service · update_record?')).toBeInTheDocument();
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
  it('shows the exact file proposal and offers a session-wide edit grant', () => {
    const approve = vi.fn(); const session = vi.fn(); const deny = vi.fn();
    render(<PermissionBanner permission={{ ...mockPermission, runId: 'native-run', toolName: 'edit_file',
      nativePreview: { tool: 'edit_file', path: 'D:\\project\\file.ts', before: 'const value = 1;', after: 'const value = 2;', baseHash: 'original' } }}
      onApprove={approve} onApproveForSession={session} onDeny={deny} />);
    expect(screen.getByText('const value = 1;')).toBeInTheDocument();
    expect(screen.getByText('const value = 2;')).toBeInTheDocument();
    expect(screen.getByText('Exact proposal')).toBeInTheDocument();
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

  it('renders the permission title', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    expect(screen.getByText('Run this command?')).toBeInTheDocument();
  });

  it('calls onApprove when option 1 (Yes) is clicked', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    fireEvent.click(screen.getByText('Yes'));
    expect(onApprove).toHaveBeenCalledTimes(1);
    expect(onDeny).not.toHaveBeenCalled();
  });

  it('calls onApproveForSession when option 2 (session approve) is clicked', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    fireEvent.click(screen.getByText('Yes, allow all commands this session'));
    expect(onApproveForSession).toHaveBeenCalledTimes(1);
    expect(onDeny).not.toHaveBeenCalled();
  });

  it('calls onDeny without reason when option 3 (No) is clicked', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    fireEvent.click(screen.getByText('No'));
    expect(onDeny).toHaveBeenCalledTimes(1);
    // Should be called without a reason argument (or with undefined)
    expect(onDeny).toHaveBeenCalledWith();
  });

  it('calls onDeny with reason text when textarea is submitted via Enter', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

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
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: false });

    expect(onDeny).not.toHaveBeenCalled();
  });

  it('does not submit on Shift+Enter (allows multiline input)', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.change(textarea, { target: { value: 'line 1' } });
    fireEvent.keyDown(textarea, { key: 'Enter', shiftKey: true });

    expect(onDeny).not.toHaveBeenCalled();
  });

  it('trims whitespace from reason before passing to onDeny', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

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
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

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
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

    fireEvent.click(screen.getByText('No'));
    expect(mockStop).not.toHaveBeenCalled();

    const textarea = screen.getByPlaceholderText('Tell Claude what to do instead');
    fireEvent.change(textarea, { target: { value: 'use echo instead' } });
    fireEvent.keyDown(textarea, { key: 'Enter' });
    expect(onDeny).toHaveBeenCalledWith('use echo instead');
    expect(mockStop).not.toHaveBeenCalled();
  });

  it('calls onDeny (cancel) at least once when Escape is pressed', () => {
    render(
      <PermissionBanner
        permission={mockPermission}
        onApprove={onApprove}
        onApproveForSession={onApproveForSession}
        onDeny={onDeny}
      />,
    );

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
