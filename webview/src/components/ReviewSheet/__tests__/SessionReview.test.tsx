import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const state = vi.hoisted(() => ({
  request: vi.fn(),
  messages: [] as unknown[],
}));
vi.mock('@/api/bridge/BridgeClient', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/BridgeClient')>()),
  getBridgeClient: () => ({ request: state.request }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamMessages: () => state.messages }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSessionId: 's1' }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDirOrNull: () => ({ workingDirectory: '/repo' }) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useChatWorkspace: () => null }));
vi.mock('../ProposalPane', () => ({ ProposalPane: () => <div data-testid="proposal" /> }));
vi.mock('../ReadOnlyPane', () => ({
  ReadOnlyPane: ({ file, revertable }: { file: { path: string }; revertable?: boolean }) => (
    <div data-testid="read-only" data-revertable={String(revertable)}>{file.path}</div>
  ),
}));
vi.mock('@/workspaces/useGitStates', () => ({ useGitStates: () => new Map() }));

import { TurnReview, WorkingTreeReview } from '../SessionReview';

const changed = (path: string, index = '.', worktree = 'M') => ({ path, origPath: null, index, worktree, kind: 'changed' });
const repository = (files: unknown[]) => ({ status: 'ok', repository: true, root: '/repo', branch: 'main', detached: false, upstream: null, ahead: 0, behind: 0, files });
const patch = (line: string) => `@@ -1 +1 @@\n-old\n+${line}\n`;

describe('the working tree view', () => {
  beforeEach(() => {
    state.request.mockReset().mockImplementation(async (type: string, payload: { path?: string; side?: string }) => {
      if (type === MessageType.GET_GIT_STATUS) return repository([changed('a.ts'), changed('b.ts', 'M', 'M')]);
      return { status: 'ok', diff: patch(`${payload.path} ${payload.side}`), truncated: false };
    });
  });

  it('draws what git diff says of the first file, with lines open to comments', async () => {
    render(<WorkingTreeReview />);

    expect(await screen.findByText('a.ts unstaged')).toBeInTheDocument();
    expect(state.request).toHaveBeenCalledWith(MessageType.GET_GIT_STATUS, { workingDir: '/repo' });
    expect(state.request).toHaveBeenCalledWith(MessageType.GET_GIT_DIFF, { workingDir: '/repo', path: 'a.ts', side: 'unstaged' });
    expect(screen.getAllByRole('button', { name: 'Comment on line 1' }).length).toBeGreaterThan(0);
  });

  it('shows a file with both sides as both, under their names', async () => {
    render(<WorkingTreeReview />);

    fireEvent.click(await screen.findByRole('button', { name: 'Changed files' }));
    const search = screen.getByRole('searchbox');
    fireEvent.change(search, { target: { value: 'missing' } });
    expect(screen.getByText('No matching files')).toBeVisible();
    fireEvent.change(search, { target: { value: 'b.ts' } });
    fireEvent.click(screen.getByRole('button', { name: /b\.ts/ }));
    expect(screen.queryByRole('searchbox')).toBeNull();

    expect(await screen.findByText('b.ts staged')).toBeInTheDocument();
    expect(screen.getByText('b.ts unstaged')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Staged' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Not staged' })).toBeInTheDocument();
  });

  it('opens on the file it was sent to', async () => {
    render(<WorkingTreeReview focusPath="b.ts" />);

    expect(await screen.findByText('b.ts staged')).toBeInTheDocument();
    expect(screen.queryByText('a.ts unstaged')).toBeNull();
  });

  it('asks again on Refresh, the tree having no event that says it moved', async () => {
    render(<WorkingTreeReview />);
    await screen.findByText('a.ts unstaged');
    state.request.mockClear();

    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));

    await waitFor(() => expect(state.request).toHaveBeenCalledWith(MessageType.GET_GIT_STATUS, { workingDir: '/repo' }));
    await waitFor(() => expect(state.request).toHaveBeenCalledWith(MessageType.GET_GIT_DIFF, expect.objectContaining({ path: 'a.ts' })));
  });

  it('shows git\'s own text for a file it draws no lines for', async () => {
    state.request.mockImplementation(async (type: string) => (type === MessageType.GET_GIT_STATUS
      ? repository([changed('logo.png')])
      : { status: 'ok', diff: 'Binary files a/logo.png and b/logo.png differ\n', truncated: false }));
    render(<WorkingTreeReview />);

    expect(await screen.findByText(/Binary files a\/logo\.png/)).toBeInTheDocument();
  });

  it('says a clean tree is clean', async () => {
    state.request.mockResolvedValue(repository([]));
    render(<WorkingTreeReview />);

    expect(await screen.findByText('The working tree has no changes.')).toBeInTheDocument();
  });

  it('gives git\'s sentence for a folder that is no repository', async () => {
    state.request.mockResolvedValue({ status: 'ok', repository: false, message: 'fatal: not a git repository' });
    render(<WorkingTreeReview />);

    expect(await screen.findByText('fatal: not a git repository')).toBeInTheDocument();
  });

  it('shows a failed read in the tool\'s words', async () => {
    state.request.mockResolvedValue({ status: 'error', error: 'fatal: bad object HEAD' });
    render(<WorkingTreeReview />);

    expect((await screen.findByRole('alert')).textContent).toBe('fatal: bad object HEAD');
  });
});

describe('the by-turn view', () => {
  const send = (uuid: string, text: string) => ({ type: 'user', uuid, message: { role: 'user', content: text } });
  const write = (uuid: string, path: string, id: string) => ({
    type: 'assistant', uuid, message: { role: 'assistant', content: [{ type: 'tool_use', id, name: 'Write', input: { file_path: path, content: 'x\n' } }] },
  });
  const done = (uuid: string, id: string) => ({ type: 'user', uuid, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content: 'ok' }] } });

  beforeEach(() => {
    state.request.mockReset().mockResolvedValue({ checkpoints: [] });
    state.messages = [];
  });

  it('opens on the newest turn, and picking one shows what that turn changed, with no revert', () => {
    state.messages = [
      send('u1', 'first'), write('a1', '/repo/a.ts', 't1'), done('r1', 't1'),
      send('u2', 'only a question'),
      send('u3', 'second'), write('a3', '/repo/b.ts', 't3'), done('r3', 't3'),
    ];
    render(<TurnReview />);

    expect(screen.getByTestId('read-only')).toHaveTextContent('/repo/b.ts');
    expect(screen.getByTestId('read-only')).toHaveAttribute('data-revertable', 'false');
    // A turn that changed nothing and ran nothing is not on the list.
    expect(screen.getAllByRole('listitem')).toHaveLength(2);

    fireEvent.click(screen.getByRole('button', { name: /first/ }));

    expect(screen.getByTestId('read-only')).toHaveTextContent('/repo/a.ts');
  });

  it('says so when no turn changed anything', () => {
    state.messages = [send('u1', 'hello')];
    render(<TurnReview />);

    expect(screen.getByText('No turn loaded here changed a file or ran a command.')).toBeInTheDocument();
  });
});
