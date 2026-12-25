import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type NativeMemoryPending, type NativeMemoryProject, type NativeMemoryView } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { MemoryPanel } from '../MemoryPanel';

const J = 'a'.repeat(32);
const W = 'b'.repeat(32);

const project = (over: Partial<NativeMemoryProject> = {}): NativeMemoryProject => ({
  id: J,
  name: 'acme-j',
  paths: ['D:\\Projects\\acme-j', 'D:\\Other\\acme-j'],
  entries: [
    { folder: J, key: 'tests', type: 'rule', summary: 'Run tests through build.sh.', body: '', trigger: null, command: null, paths: [],
      source: 'chat', sessionId: 's1', createdAt: '2026-11-10T09:00:00.000Z', updatedAt: '2026-11-10T09:00:00.000Z', confirmedAt: null },
    { folder: J, key: 'note-cargo-test-1a2b3c4d', type: 'lesson', summary: '`cargo test` failed; `build.sh desktop-test` worked instead.', body: 'detail',
      trigger: 'error could not find cargo.toml', command: 'cargo test', paths: ['desktop'], source: 'harness', sessionId: 's2',
      createdAt: '2026-11-11T09:00:00.000Z', updatedAt: '2026-11-11T09:00:00.000Z', confirmedAt: '2026-11-12T09:00:00.000Z',
      uses: { count: 3, lastAt: '2026-11-12T09:00:00.000Z' } },
  ],
  problems: [{ file: 'bad.md', reason: 'its frontmatter is not closed with ---' }],
  archived: 2,
  ...over,
});

const waiting = (over: Partial<NativeMemoryPending> = {}): NativeMemoryPending => ({
  id: 'p1', tool: 'set_memory', scope: 'global', folders: [], key: 'tone', type: 'rule', text: 'Be brief.', before: 'Be verbose.',
  sessionId: 's1', createdAt: '2026-11-12T09:00:00.000Z', ...over,
});

const view = (over: Partial<NativeMemoryView> = {}): NativeMemoryView => ({
  enabled: true,
  entries: [{ key: 'tone', text: 'Answer in Turkish.', source: 'settings' }],
  bytes: 26,
  promptBytes: 8192,
  capture: true,
  refine: true,
  projects: [project(), project({ id: W, name: 'acme-w', paths: ['D:\\Projects\\acme-w'], entries: [], problems: [], archived: 0 })],
  pending: [],
  ...over,
});

beforeEach(() => {
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_MEMORY) return view();
    if (type === MessageType.UPDATE_NATIVE_MEMORY) return view(payload as Partial<NativeMemoryView>);
    return view();
  });
});

const group = (id: string) => document.querySelector(`[data-memory-project="${id}"]`) as HTMLElement;
const open = async (id: string) => {
  await screen.findByDisplayValue('Answer in Turkish.');
  fireEvent.click(within(group(id)).getByRole('button', { expanded: false }));
};

describe('memory options', () => {
  it('shows the three options as the core has them, and the defaults of a view that names none', async () => {
    const { unmount } = render(<MemoryPanel />);
    expect(await screen.findByRole('switch', { name: 'Save notes automatically' })).toBeChecked();
    expect(screen.getByRole('switch', { name: 'Let the side model word them' })).toBeChecked();
    expect(screen.getByRole('combobox', { name: 'Memory at the start of a chat' })).toHaveTextContent('8 KiB');
    expect(screen.getByText('Storage has no limit. This only bounds what every chat carries up front.')).toBeInTheDocument();
    unmount();

    bridge.send.mockImplementation(async () => ({ enabled: true, entries: [], bytes: 0 }));
    render(<MemoryPanel />);
    expect(await screen.findByRole('switch', { name: 'Save notes automatically' })).toBeChecked();
    expect(screen.getByRole('combobox', { name: 'Memory at the start of a chat' })).toHaveTextContent('8 KiB');
    expect(screen.getByText('No project has memory yet. In a chat of that project, write “remember this for this project: …”.')).toBeInTheDocument();
    expect(document.querySelector('[data-memory-pending]')).toBeNull();
  });

  it('saves each option when it changes, and the side model switch follows the first one', async () => {
    render(<MemoryPanel />);
    fireEvent.click(await screen.findByRole('switch', { name: 'Let the side model word them' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY, { refine: false }));
    fireEvent.click(screen.getByRole('switch', { name: 'Learn from corrections and struggles' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY, { curate: false }));

    fireEvent.click(screen.getByRole('switch', { name: 'Save notes automatically' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY, { capture: false }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Let the side model word them' })).toBeDisabled());
    expect(screen.getByRole('switch', { name: 'Let the side model word them' })).not.toBeChecked();
    expect(screen.getByRole('switch', { name: 'Learn from corrections and struggles' })).toBeDisabled();

    fireEvent.click(screen.getByRole('combobox', { name: 'Memory at the start of a chat' }));
    fireEvent.click(await screen.findByRole('option', { name: '32 KiB' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY, { promptBytes: 32768 }));
  });

  it('lists a ceiling set by hand beside the usual ones', async () => {
    bridge.send.mockImplementation(async () => view({ promptBytes: 12288 }));
    render(<MemoryPanel />);
    const select = await screen.findByRole('combobox', { name: 'Memory at the start of a chat' });
    expect(select).toHaveTextContent('12 KiB');
    fireEvent.click(select);
    // The option in force carries a check mark after its label.
    expect((await screen.findAllByRole('option')).map(option => (option.textContent ?? '').replace('✓', ''))).toEqual(
      ['4 KiB', '8 KiB', '12 KiB', '16 KiB', '32 KiB', '64 KiB']);
  });
});

describe('saves that waited for the user', () => {
  it('come first, then what is remembered, and the switches last', async () => {
    bridge.send.mockImplementation(async () => view({ pending: [waiting()] }));
    render(<MemoryPanel />);
    await screen.findByRole('region', { name: 'Waiting for you' });
    expect(screen.getAllByRole('region').map(region => region.getAttribute('aria-label')).filter(Boolean))
      .toEqual(['Waiting for you', 'For every chat', 'Projects', 'How memory works']);
  });

  it('shows what waits, where it goes, and approves or discards it by id', async () => {
    const forProject = waiting({ id: 'p2', scope: 'project', folders: [{ id: J, name: 'acme-j' }, { id: W, name: 'acme-w' }],
      key: 'tests', type: 'lesson', text: 'Run tests through build.sh.', before: null });
    const removal = waiting({ id: 'p3', tool: 'delete_memory', key: 'old', text: null, before: 'An old rule.' });
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.RESOLVE_NATIVE_MEMORY_PENDING) return view({ pending: [] });
      return view({ pending: [waiting(), forProject, removal] });
    });
    render(<MemoryPanel />);
    const section = await screen.findByRole('region', { name: 'Waiting for you' });
    const item = (id: string) => section.querySelector(`[data-memory-pending-item="${id}"]`) as HTMLElement;
    expect(within(item('p1')).getByText('Be brief.')).toBeInTheDocument();
    expect(within(item('p1')).getByText('Be verbose.')).toBeInTheDocument();
    expect(within(item('p1')).getByText('For every chat')).toBeInTheDocument();
    expect(within(item('p2')).getByText('For acme-j, acme-w')).toBeInTheDocument();
    expect(within(item('p2')).getByText('Note')).toBeInTheDocument();
    expect(within(item('p3')).getByText('Removes this entry.')).toBeInTheDocument();

    fireEvent.click(within(item('p2')).getByRole('button', { name: 'Discard: tests' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.RESOLVE_NATIVE_MEMORY_PENDING, { id: 'p2', approved: false }));
    await waitFor(() => expect(document.querySelector('[data-memory-pending]')).toBeNull());
  });

  it('gives the keyboard to the next one after an answer, and to the add button after the last', async () => {
    let left = [waiting(), waiting({ id: 'p2', key: 'tests' })];
    bridge.send.mockImplementation(async (type: string, payload?: { id?: string }) => {
      if (type === MessageType.RESOLVE_NATIVE_MEMORY_PENDING) left = left.filter(item => item.id !== payload?.id);
      return view({ pending: left });
    });
    render(<MemoryPanel />);
    const section = await screen.findByRole('region', { name: 'Waiting for you' });
    fireEvent.click(within(section).getAllByRole('button', { name: /^Approve/ })[0]);
    // The entry, not its button: the same key pressed again approves nothing.
    await waitFor(() => expect(section.querySelector('[data-memory-pending-item="p2"]')).toHaveFocus());
    fireEvent.click(within(section).getByRole('button', { name: 'Discard: tests' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Add an entry' })).toHaveFocus());
  });

  it('approves one', async () => {
    bridge.send.mockImplementation(async (type: string) =>
      view({ pending: type === MessageType.RESOLVE_NATIVE_MEMORY_PENDING ? [] : [waiting()] }));
    render(<MemoryPanel />);
    fireEvent.click(await screen.findByRole('button', { name: 'Approve: tone' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.RESOLVE_NATIVE_MEMORY_PENDING, { id: 'p1', approved: true }));
  });
});

describe('project memory', () => {
  it('lists each project folded, with its name, first path and count', async () => {
    render(<MemoryPanel />);
    await screen.findByDisplayValue('Answer in Turkish.');
    const first = within(group(J));
    expect(first.getByText('acme-j')).toBeInTheDocument();
    expect(first.getByText('D:\\Projects\\acme-j')).toBeInTheDocument();
    expect(first.getByText('Entries: 2')).toBeInTheDocument();
    expect(within(group(W)).getByText('Entries: 0')).toBeInTheDocument();
    expect(document.querySelector('[data-memory-project-entry]')).toBeNull();
  });

  it('shows an opened project: kinds, who saved each entry, unreadable files and the archive', async () => {
    render(<MemoryPanel />);
    await open(J);
    const rule = group(J).querySelector('[data-memory-project-entry="tests"]') as HTMLElement;
    const note = group(J).querySelector('[data-memory-project-entry="note-cargo-test-1a2b3c4d"]') as HTMLElement;
    expect(within(rule).getByText('Rule')).toBeInTheDocument();
    expect(within(rule).getByText('Saved from a chat')).toBeInTheDocument();
    expect(within(note).getByText('Note')).toBeInTheDocument();
    expect(within(note).getByText('Learned by the app')).toBeInTheDocument();
    expect(within(note).getByText('Used: 3')).toBeInTheDocument();
    expect(within(rule).queryByText(/Used:/)).toBeNull();
    expect(group(J).querySelector('[data-memory-problems]')).toHaveTextContent('bad.md: its frontmatter is not closed with ---');
    expect(within(group(J)).getByText('Archived: 2')).toBeInTheDocument();
    // A project with nothing archived offers no archive to delete.
    await open(W);
    expect(within(group(W)).queryByRole('button', { name: 'Delete archive' })).toBeNull();
  });

  it('saves an edited summary with its folder when it is left, and deletes an entry with its folder', async () => {
    render(<MemoryPanel />);
    await open(J);
    const input = within(group(J)).getByDisplayValue('Run tests through build.sh.');
    fireEvent.blur(input);
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY, expect.anything());
    fireEvent.change(input, { target: { value: 'Always run tests through build.sh.' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    fireEvent.blur(input);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY,
      { key: 'tests', text: 'Always run tests through build.sh.', folder: J }));

    fireEvent.click(within(group(J)).getByRole('button', { name: 'Delete: tests' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_MEMORY_ENTRY, { key: 'tests', folder: J }));
    // The project stays open across the reload that follows a change.
    expect(group(J).querySelector('[data-memory-project-entry]')).not.toBeNull();
  });

  it('gives the keyboard to the control it was moving to when leaving a text saved it', async () => {
    render(<MemoryPanel />);
    await open(J);
    const own = within(group(J));
    const text = own.getByDisplayValue('Run tests through build.sh.');
    const next = own.getByRole('button', { name: 'Delete: note-cargo-test-1a2b3c4d' });
    fireEvent.change(text, { target: { value: 'Always run tests through build.sh.' } });
    fireEvent.blur(text, { relatedTarget: next });
    expect(next).toBeDisabled();
    await waitFor(() => expect(next).toHaveFocus());
  });

  it('gives the keyboard to the next entry after a delete, and to the add button after the last and after the archive', async () => {
    let entries = project().entries;
    let archived = 1;
    bridge.send.mockImplementation(async (type: string, payload?: { key?: string }) => {
      if (type === MessageType.DELETE_NATIVE_MEMORY_ENTRY) entries = entries.filter(entry => entry.key !== payload?.key);
      if (type === MessageType.DELETE_NATIVE_MEMORY_ARCHIVE) archived = 0;
      return view({ projects: [project({ entries, archived })] });
    });
    render(<MemoryPanel />);
    await open(J);
    const own = within(group(J));
    fireEvent.click(own.getByRole('button', { name: 'Delete: tests' }));
    await waitFor(() => expect(own.getByRole('button', { name: 'Delete: note-cargo-test-1a2b3c4d' })).toHaveFocus());
    fireEvent.click(own.getByRole('button', { name: 'Delete: note-cargo-test-1a2b3c4d' }));
    await waitFor(() => expect(own.getByRole('button', { name: 'Add a rule' })).toHaveFocus());

    const archive = own.getByRole('button', { name: 'Delete archive' });
    archive.focus();
    fireEvent.click(archive);
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete archive' }));
    await waitFor(() => expect(own.queryByRole('button', { name: 'Delete archive' })).toBeNull());
    await waitFor(() => expect(own.getByRole('button', { name: 'Add a rule' })).toHaveFocus());
  });

  it('adds a rule to a project from a form that stays folded until asked for', async () => {
    render(<MemoryPanel />);
    await open(W);
    const scope = within(group(W));
    expect(scope.queryByLabelText('Name')).toBeNull();
    fireEvent.click(scope.getByRole('button', { name: 'Add a rule' }));
    await waitFor(() => expect(scope.getByLabelText('Name')).toHaveFocus());
    fireEvent.change(scope.getByLabelText('Name'), { target: { value: 'style' } });
    fireEvent.change(scope.getByLabelText('Text'), { target: { value: 'Tabs, not spaces.' } });
    fireEvent.click(scope.getByRole('button', { name: 'Add' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_MEMORY_ENTRY,
      { key: 'style', text: 'Tabs, not spaces.', folder: W, type: 'rule' }));
    await waitFor(() => expect(scope.queryByLabelText('Name')).toBeNull());
    await waitFor(() => expect(scope.getByRole('button', { name: 'Add a rule' })).toHaveFocus());
  });

  it('keeps the form open and says why when the core refuses a new rule', async () => {
    render(<MemoryPanel />);
    await open(W);
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.CREATE_NATIVE_MEMORY_ENTRY) throw new Error('Memory already has an entry named "style".');
      return view();
    });
    const scope = within(group(W));
    fireEvent.click(scope.getByRole('button', { name: 'Add a rule' }));
    fireEvent.change(scope.getByLabelText('Name'), { target: { value: 'style' } });
    fireEvent.change(scope.getByLabelText('Text'), { target: { value: 'Tabs.' } });
    fireEvent.click(scope.getByRole('button', { name: 'Add' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('already has an entry');
    expect(scope.getByLabelText('Name')).toHaveValue('style');
  });

  it('deletes the archive only after a confirmation that says how much goes', async () => {
    render(<MemoryPanel />);
    await open(J);
    fireEvent.click(within(group(J)).getByRole('button', { name: 'Delete archive' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete the archive of acme-j?' });
    expect(within(dialog).getByText('Archived entries: 2. They are deleted for good.')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_MEMORY_ARCHIVE, expect.anything());

    fireEvent.click(within(group(J)).getByRole('button', { name: 'Delete archive' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete archive' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_MEMORY_ARCHIVE, { folder: J }));
  });

  it('points out the entries that need a look and can show only those', async () => {
    const [rule, note] = project().entries;
    const marked = project({
      entries: [
        { ...rule, health: [] },
        { ...note, files: ['src/Map3D.java', 'src/Tiles.java'], health: ['gone', 'similar'], similarTo: 'tests' },
      ],
    });
    bridge.send.mockImplementation(async () => view({ projects: [marked] }));
    render(<MemoryPanel />);
    await open(J);
    const scope = within(group(J));
    const row = group(J).querySelector('[data-memory-project-entry="note-cargo-test-1a2b3c4d"]') as HTMLElement;
    expect(within(row).getByText('Gone')).toHaveAttribute('title', 'Every folder and file it names is gone.');
    expect(within(row).getByText('Same as tests')).toBeInTheDocument();
    expect(within(row).getByText('Files: src/Map3D.java, src/Tiles.java')).toBeInTheDocument();
    expect(group(J).querySelectorAll('[data-memory-project-entry]')).toHaveLength(2);
    fireEvent.click(scope.getByRole('button', { name: 'Needs a look: 1' }));
    expect(group(J).querySelectorAll('[data-memory-project-entry]')).toHaveLength(1);
    fireEvent.click(scope.getByRole('button', { name: 'Show all' }));
    expect(group(J).querySelectorAll('[data-memory-project-entry]')).toHaveLength(2);
  });

  it('says how a note did on reruns, marks one not helpful and takes a mark back with its hash', async () => {
    const [rule, note] = project().entries;
    const marked = project({
      entries: [
        rule,
        { ...note, hash: 'feed', notHelpfulAt: '2026-11-20T10:00:00.000Z', health: ['unhelpful'],
          uses: { count: 3, lastAt: '2026-11-12T09:00:00.000Z', passed: 1, failed: 3 } },
      ],
    });
    bridge.send.mockImplementation(async (type: string) => (type === MessageType.GET_NATIVE_MEMORY ? view({ projects: [marked] }) : view()));
    render(<MemoryPanel />);
    await open(J);
    const row = group(J).querySelector('[data-memory-project-entry="note-cargo-test-1a2b3c4d"]') as HTMLElement;
    expect(within(row).getByText('Passed on rerun: 1 of 4')).toBeInTheDocument();
    expect(within(row).getByText('Not helpful')).toHaveAttribute('title', expect.stringContaining('three times'));
    // A rule nobody marked has neither.
    const ruleRow = group(J).querySelector('[data-memory-project-entry="tests"]') as HTMLElement;
    expect(ruleRow.querySelector('[data-memory-reruns]')).toBeNull();
    expect(within(ruleRow).queryByRole('button', { name: /Helpful again/ })).toBeNull();
    fireEvent.click(within(row).getByRole('button', { name: 'Helpful again: note-cargo-test-1a2b3c4d' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_MEMORY_ENTRY_HELPFUL,
      { folder: J, key: 'note-cargo-test-1a2b3c4d', hash: 'feed', helpful: true }));
  });

  it('offers no filter when nothing needs a look', async () => {
    render(<MemoryPanel />);
    await open(J);
    expect(group(J).querySelector('[data-memory-needs-look]')).toBeNull();
    expect(group(J).querySelector('[data-memory-health]')).toBeNull();
  });
});
