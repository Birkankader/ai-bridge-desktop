import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { MessageType } from '@/shared';
import { resetEditorMemories } from '../editorMemory';
import { createSkillsCore, isolated, renderSkills, sentOf, skill, textFile, where, type SkillsCore } from './skillsCore';
import { chooseValue } from '@/components/Select/__tests__/choose';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/hooks/useStartSkillChat', () => ({ useStartSkillChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

let core: SkillsCore;
const sent = sentOf(bridge);
const dialog = () => screen.getByRole('dialog');
const row = (path: string) => document.querySelector(`[data-skill-file-row="${path}"]`) as HTMLElement | null;
const fileEditor = () => document.querySelector('[data-skill-file-editor]') as HTMLElement;
const textOfFile = (path: string) => screen.getByLabelText(`Text of ${path}`);

beforeEach(() => {
  resetEditorMemories();
  bridge.isConnected = true;
  core = createSkillsCore(bridge);
  core.skills = [
    skill('release', {
      files: [
        textFile('references/steps.md', '1. Tag'),
        { path: 'scripts/tool.bin', bytes: 2048, text: false, tooLarge: false, sha256: 'bin' },
        { path: 'references/huge.md', bytes: 300 * 1024, text: true, tooLarge: true, sha256: null },
      ],
    }),
    skill('gis-review', { source: 'app', editable: false, path: null, files: [textFile('references/crs.md', 'EPSG')] }),
  ];
  core.contents = { release: { 'references/steps.md': '1. Tag' }, 'gis-review': { 'references/crs.md': 'EPSG' } };
});

afterEach(() => {
  cleanup();
  resetEditorMemories();
});

async function openRelease() {
  renderSkills('/skills/release');
  await screen.findByRole('heading', { level: 2, name: '/release' });
}

describe("a skill's own files", () => {
  it('lists them by folder with their sizes, says the limits, and that scripts are never run by the app', async () => {
    await openRelease();
    const files = document.querySelector('[data-skill-files]') as HTMLElement;
    expect(within(files).getByText('Up to 64 files under references/ and scripts/, at most 4 folders deep, 128 KiB each.')).toBeInTheDocument();
    expect(within(files).getByText(/The app never runs anything in scripts\//)).toBeInTheDocument();
    const tree = document.querySelector('[data-skill-file-tree]') as HTMLElement;
    // references/ first, then scripts/, each with its files.
    expect(within(tree).getAllByText(/^(references|scripts)\/$/).map(item => item.textContent)).toEqual(['references/', 'scripts/']);
    expect(within(row('scripts/tool.bin') as HTMLElement).getByText('2 KiB')).toBeInTheDocument();
    expect(within(row('references/steps.md') as HTMLElement).getByText('0.1 KiB')).toBeInTheDocument();
  });

  it('lists a file that is not text or is too large with its size, never opens it, and can still delete it', async () => {
    await openRelease();
    expect(within(row('scripts/tool.bin') as HTMLElement).getByText('not text, not opened here')).toBeInTheDocument();
    expect(within(row('references/huge.md') as HTMLElement).getByText('over 128 KiB, not opened here')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open scripts/tool.bin' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Open references/huge.md' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Open references/steps.md' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Delete scripts/tool.bin' }));
    expect(await screen.findByText(`Delete ${isolated('scripts/tool.bin')}?`)).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(row('scripts/tool.bin')).toBeNull());
    expect(sent(MessageType.DELETE_NATIVE_SKILL_FILE)).toEqual([{ name: 'release', path: 'scripts/tool.bin', baseDigest: 'bin' }]);
  });

  it('makes a new file in the chosen folder, opens it, and saves its text with the digest it got', async () => {
    await openRelease();
    chooseValue(screen.getByLabelText('Folder'), 'scripts');
    fireEvent.click(screen.getByRole('button', { name: 'New file' }));
    fireEvent.change(screen.getByLabelText('File name in scripts/'), { target: { value: 'check.py' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create file' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)).toEqual([{ name: 'release', path: 'scripts/check.py', content: '' }]));
    expect(await screen.findByText('File created. Write its text and save it.')).toBeInTheDocument();
    expect(row('scripts/check.py')).not.toBeNull();
    const created = core.skills[0].files.find(file => file.path === 'scripts/check.py');

    fireEvent.change(textOfFile('scripts/check.py'), { target: { value: 'print(1)' } });
    fireEvent.click(within(fileEditor()).getByRole('button', { name: 'Save file' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)[1]).toEqual({
      name: 'release', path: 'scripts/check.py', content: 'print(1)', baseDigest: created?.sha256,
    }));
    expect(await screen.findByText('File saved.')).toBeInTheDocument();
    expect(core.contents.release['scripts/check.py']).toBe('print(1)');
  });

  it('shows a refusal of a new file under its name', async () => {
    core.refuseFile = '[field path] A file name uses letters, digits, ., - and _.';
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'New file' }));
    fireEvent.change(screen.getByLabelText('File name in references/'), { target: { value: 'bad name.md' } });
    fireEvent.keyDown(screen.getByLabelText('File name in references/'), { key: 'Enter' });
    expect(await screen.findByText('A file name uses letters, digits, ., - and _.')).toHaveAttribute('data-field-error', 'path');
  });

  it('opens a text file, saves it, and says when it changed outside the app, reading it again on Reload', async () => {
    await openRelease();
    const base = core.skills[0].files[0].sha256;
    fireEvent.click(screen.getByRole('button', { name: 'Open references/steps.md' }));
    expect(await screen.findByLabelText('Text of references/steps.md')).toHaveValue('1. Tag');
    fireEvent.change(textOfFile('references/steps.md'), { target: { value: '1. Tag\n2. Push' } });
    fireEvent.click(within(fileEditor()).getByRole('button', { name: 'Save file' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)).toEqual([{
      name: 'release', path: 'references/steps.md', content: '1. Tag\n2. Push', baseDigest: base,
    }]));
    expect(await screen.findByText('File saved.')).toBeInTheDocument();

    fireEvent.change(textOfFile('references/steps.md'), { target: { value: 'Mine' } });
    core.changeFileOutside('release', 'references/steps.md', 'Theirs');
    fireEvent.click(within(fileEditor()).getByRole('button', { name: 'Save file' }));
    expect(await screen.findByText('This file changed outside the app since you opened it. Nothing was saved.')).toBeInTheDocument();
    expect(textOfFile('references/steps.md')).toHaveValue('Mine');
    fireEvent.click(within(document.querySelector('[data-skill-file-stale]') as HTMLElement).getByRole('button', { name: 'Reload' }));
    await waitFor(() => expect(textOfFile('references/steps.md')).toHaveValue('Theirs'));
    expect(document.querySelector('[data-skill-file-stale]')).toBeNull();
  });

  it("shows a refusal of a file's text under the text", async () => {
    core.refuseFile = '[field content] A file holds at most 128 KiB.';
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'Open references/steps.md' }));
    fireEvent.change(await screen.findByLabelText('Text of references/steps.md'), { target: { value: 'x' } });
    fireEvent.click(within(fileEditor()).getByRole('button', { name: 'Save file' }));
    expect(await screen.findByText('A file holds at most 128 KiB.')).toHaveAttribute('data-field-error', 'content');
  });

  it('asks before closing a file with unsaved text, and before leaving the editor with it', async () => {
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'Open references/steps.md' }));
    fireEvent.change(await screen.findByLabelText('Text of references/steps.md'), { target: { value: 'Mine' } });
    fireEvent.click(within(fileEditor()).getByRole('button', { name: 'Close' }));
    expect(await screen.findByText(`Close ${isolated('references/steps.md')} without saving?`)).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Stay' }));
    expect(textOfFile('references/steps.md')).toHaveValue('Mine');

    fireEvent.click(screen.getByRole('button', { name: 'Back to skills' }));
    expect(await screen.findByText('Leave without saving?')).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Leave' }));
    await waitFor(() => expect(where()).toBe('/skills'));
  });

  it('renames or moves a file with its digest, and shows a refusal under the new path', async () => {
    await openRelease();
    const base = core.skills[0].files[0].sha256;
    fireEvent.click(screen.getByRole('button', { name: 'Rename or move references/steps.md' }));
    expect(screen.getByLabelText('New path')).toHaveValue('references/steps.md');
    core.refuseFile = '[field path] A file goes under references/ or scripts/.';
    fireEvent.change(screen.getByLabelText('New path'), { target: { value: 'steps.md' } });
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));
    expect(await screen.findByText('A file goes under references/ or scripts/.')).toHaveAttribute('data-field-error', 'path');

    core.refuseFile = undefined;
    fireEvent.change(screen.getByLabelText('New path'), { target: { value: 'references/guide/steps.md' } });
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));
    await waitFor(() => expect(row('references/guide/steps.md')).not.toBeNull());
    expect(row('references/steps.md')).toBeNull();
    const moves = sent(MessageType.UPDATE_NATIVE_SKILL_FILE);
    expect(moves[moves.length - 1]).toEqual({
      name: 'release', path: 'references/steps.md', newPath: 'references/guide/steps.md', baseDigest: base,
    });
    expect(within(document.querySelector('[data-skill-file-tree]') as HTMLElement).getByText('guide/')).toBeInTheDocument();
  });

  it('keeps a file with unsaved text from moving', async () => {
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'Open references/steps.md' }));
    fireEvent.change(await screen.findByLabelText('Text of references/steps.md'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Rename or move references/steps.md' }));
    fireEvent.change(screen.getByLabelText('New path'), { target: { value: 'references/other.md' } });
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));
    expect(await screen.findByText("Save or discard the file's changes first.")).toBeInTheDocument();
    expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)).toEqual([]);
  });

  it('deletes a file after a confirm, and keeps it when the confirm is cancelled', async () => {
    await openRelease();
    const base = core.skills[0].files[0].sha256;
    fireEvent.click(screen.getByRole('button', { name: 'Delete references/steps.md' }));
    expect(await screen.findByText(`Delete ${isolated('references/steps.md')}?`)).toBeInTheDocument();
    expect(dialog()).toHaveTextContent("The file is deleted from the skill's folder.");
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Cancel' }));
    expect(sent(MessageType.DELETE_NATIVE_SKILL_FILE)).toEqual([]);

    fireEvent.click(screen.getByRole('button', { name: 'Delete references/steps.md' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(row('references/steps.md')).toBeNull());
    expect(sent(MessageType.DELETE_NATIVE_SKILL_FILE)).toEqual([{ name: 'release', path: 'references/steps.md', baseDigest: base }]);
  });

  it('adds files from disk into the chosen folder and says what it left out and why', async () => {
    core.addAnswer = {
      added: [{ path: 'notes.md', text: 'Notes' }],
      skipped: [{ name: 'big.pdf', reason: 'too_large' }, { name: 'shortcut', reason: 'link' }],
    };
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'Add files from disk…' }));
    await waitFor(() => expect(row('references/notes.md')).not.toBeNull());
    expect(bridge.send).toHaveBeenCalledWith(MessageType.ADD_NATIVE_SKILL_FILES, { name: 'release', folder: 'references' }, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    const added = document.querySelector('[data-skill-added]') as HTMLElement;
    expect(within(added).getByText('1 file added.')).toBeInTheDocument();
    expect(within(added).getByText('2 files were left out:')).toBeInTheDocument();
    expect(added).toHaveTextContent('big.pdf: larger than 128 KiB');
    expect(added).toHaveTextContent('shortcut: it is a link, which the app does not follow');
  });

  it('does nothing when the dialog on the computer is closed', async () => {
    await openRelease();
    fireEvent.click(screen.getByRole('button', { name: 'Add files from disk…' }));
    await waitFor(() => expect(sent(MessageType.ADD_NATIVE_SKILL_FILES)).toHaveLength(1));
    expect(document.querySelector('[data-skill-added]')).toBeNull();
  });

  it("keeps the form's unsaved changes when a file changes", async () => {
    await openRelease();
    fireEvent.change(screen.getByLabelText('Description'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Delete scripts/tool.bin' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(row('scripts/tool.bin')).toBeNull());
    expect(screen.getByLabelText('Description')).toHaveValue('Mine');
  });

  it("opens the app's files to read only: no new file, no move, no delete, and the text cannot be changed", async () => {
    renderSkills('/skills/gis-review');
    await screen.findByRole('heading', { level: 2, name: '/gis-review' });
    expect(screen.queryByRole('button', { name: 'New file' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete references/crs.md' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Rename or move references/crs.md' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open references/crs.md' }));
    expect(await screen.findByLabelText('Text of references/crs.md')).toHaveAttribute('readonly');
    expect(within(fileEditor()).queryByRole('button', { name: 'Save file' })).toBeNull();
  });
});
