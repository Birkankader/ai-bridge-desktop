import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { MessageType } from '@/shared';
import { DRAFT_TIMEOUT_MS } from '../DraftBox';
import { resetEditorMemories } from '../editorMemory';
import {
  createSkillsCore,
  renderSkills,
  sentOf,
  skill,
  textFile,
  where,
  type Draft,
  type SkillsCore,
} from './skillsCore';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(), isConnected: true }));
const tryIt = vi.hoisted(() => ({ block: null as null | 'noProject' | 'notBuiltIn', start: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/hooks/useStartSkillChat', () => ({ useStartSkillChat: () => tryIt }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

let core: SkillsCore;
const sent = sentOf(bridge);
const dialog = () => screen.getByRole('dialog');
const checkbox = (name: string) => screen.getByRole('checkbox', { name });

beforeEach(() => {
  resetEditorMemories();
  bridge.isConnected = true;
  tryIt.block = null;
  tryIt.start.mockReset();
  core = createSkillsCore(bridge);
  core.skills = [
    skill('release', {
      description: 'Tag and publish a release', instructions: 'Tag $ARGUMENTS, then publish it.', modelInvocable: false,
      argumentHint: '<version>', allowedTools: ['Read'], files: [textFile('references/steps.md', '1. Tag')],
    }),
    skill('gis-review', { source: 'app', editable: false, path: null }),
    skill('tiles', { source: 'plugin', plugin: 'gis-kit', editable: false, path: null }),
  ];
  core.contents = { release: { 'references/steps.md': '1. Tag' } };
});

afterEach(() => {
  cleanup();
  resetEditorMemories();
});

describe('the skill editor', () => {
  it('opens a skill named by the path with its fields, who starts it, its hint, its tools, its files and its SKILL.md', async () => {
    renderSkills('/skills/release');
    expect(await screen.findByRole('heading', { level: 2, name: '/release' })).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('release');
    expect(screen.getByLabelText('Description')).toHaveValue('Tag and publish a release');
    expect(screen.getByLabelText('Instructions')).toHaveValue('Tag $ARGUMENTS, then publish it.');
    expect(screen.getByText('The words typed after /release go where you write $ARGUMENTS, and also at the end of the message.')).toBeInTheDocument();
    expect(checkbox('The agent can use it by itself')).not.toBeChecked();
    expect(checkbox('Show it as a / command')).toBeChecked();
    expect(screen.getByLabelText('Argument hint')).toHaveValue('<version>');
    const tools = document.querySelector('[data-skill-allowed-tools]') as HTMLElement;
    expect(within(tools).getByText('Read')).toBeInTheDocument();
    expect(within(tools).getByText(/In AI Bridge it approves nothing/)).toBeInTheDocument();
    expect(document.querySelector('[data-skill-file-row="references/steps.md"]')).not.toBeNull();
    expect(document.querySelector('[data-skill-file-text]')).toHaveTextContent('Tag $ARGUMENTS');

    // The preview: the agent is not offered it, and /release puts the typed words where $ARGUMENTS is.
    const preview = document.querySelector('[data-skill-preview]') as HTMLElement;
    expect(within(preview).getByText('The agent is not offered this skill; only /release starts it.')).toBeInTheDocument();
    const command = preview.querySelector('[data-preview-command] pre') as HTMLElement;
    expect(command.textContent).toBe('Tag ‹what you type after /release›, then publish it.\n\n## The task\n\n‹what you type after /release›');
  });

  it('counts what is typed, and updates the preview from the fields on screen', async () => {
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Tags\nreleases' } });
    expect(screen.getByLabelText('Description')).toHaveValue('Tags releases');
    expect(screen.getByText('13 / 1024')).toBeInTheDocument();
    fireEvent.click(checkbox('The agent can use it by itself'));
    const preview = document.querySelector('[data-preview-agent]') as HTMLElement;
    expect(within(preview).getByText('In every chat, the agent\'s list of skills has this line:').nextElementSibling).toHaveTextContent('release: Tags releases');
    fireEvent.change(screen.getByLabelText('Argument hint'), { target: { value: 'a\tb' } });
    expect(screen.getByText('One line, without control characters such as tabs.')).toBeInTheDocument();
    expect(screen.getByLabelText('Argument hint')).toHaveAttribute('aria-invalid', 'true');
  });

  it('saves the fields with the digest it opened and stays, saying so', async () => {
    renderSkills('/skills/release');
    const base = core.skills[0].sha256;
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Ships a release' } });
    fireEvent.change(screen.getByLabelText('Add a tool'), { target: { value: 'Bash(git tag:*)' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    fireEvent.click(screen.getByRole('button', { name: 'Remove Read' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL)).toEqual([{
      name: 'release', baseDigest: base, description: 'Ships a release', instructions: 'Tag $ARGUMENTS, then publish it.',
      modelInvocable: false, userInvocable: true, argumentHint: '<version>', allowedTools: ['Bash(git tag:*)'],
    }]));
    expect(await screen.findByText('Saved.')).toBeInTheDocument();
    expect(where()).toBe('/skills/release');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('says that both ways off starts nothing, and shows the refusal at Who can start it', async () => {
    core.refuse = '[field modelInvocable] A skill with both ways off cannot be started.';
    renderSkills('/skills/release');
    fireEvent.click(await screen.findByRole('checkbox', { name: 'Show it as a / command' }));
    expect(screen.getByText('With both off, nobody can start this skill. Keep at least one on.')).toBeInTheDocument();
    // No / command: the $ARGUMENTS hint goes, and the preview says so.
    expect(document.querySelector('[data-arguments-hint]')).toBeNull();
    expect(screen.getByText('No / command: only the agent uses this skill.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    const shown = await screen.findByText('A skill with both ways off cannot be started.');
    expect(shown).toHaveAttribute('data-field-error', 'invocation');
    expect(document.querySelector('[data-skill-invocation]')).toContainElement(shown);
  });

  it.each([
    ['description', 'Description', 'A skill needs a description.'],
    ['argumentHint', 'Argument hint', 'An argument hint is one line of at most 200 characters.'],
    ['allowedTools', null, 'A skill lists at most 32 tools.'],
  ])('shows a refusal of %s under its field and keeps what was typed', async (named, label, sentence) => {
    core.refuse = `[field ${named}] ${sentence}`;
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Instructions'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(sentence)).toHaveAttribute('data-field-error', named);
    if (label) expect(screen.getByLabelText(label)).toHaveAttribute('aria-describedby', expect.stringContaining('error'));
    expect(screen.getByLabelText('Instructions')).toHaveValue('Mine');
  });

  it('says when SKILL.md changed outside the app, saves nothing, and reads it again on Reload', async () => {
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Mine' } });
    core.changeSkillOutside('release', { description: 'Theirs' });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText("This skill's SKILL.md changed outside the app since you opened it. Nothing was saved.")).toBeInTheDocument();
    expect(screen.getByLabelText('Description')).toHaveValue('Mine');
    fireEvent.click(screen.getByRole('button', { name: 'Reload' }));
    await waitFor(() => expect(screen.getByLabelText('Description')).toHaveValue('Theirs'));
    expect(document.querySelector('[data-skill-stale]')).toBeNull();
  });

  it('asks before a rename, saying the command changes, and opens the new name', async () => {
    renderSkills('/skills/release');
    const base = core.skills[0].sha256;
    fireEvent.change(await screen.findByLabelText('Name'), { target: { value: 'ship' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Rename release to ship?')).toBeInTheDocument();
    expect(within(dialog()).getByText(/\/release becomes \/ship/)).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Cancel' }));
    expect(sent(MessageType.UPDATE_NATIVE_SKILL)).toEqual([]);

    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Rename and save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL)[0]).toMatchObject({ name: 'release', newName: 'ship', baseDigest: base }));
    await waitFor(() => expect(where()).toBe('/skills/ship'));
    expect(await screen.findByText('Saved.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 2, name: '/ship' })).toBeInTheDocument();
  });

  it('says what is wrong with a name as it is typed', async () => {
    core.skills = [...core.skills, skill('lint')];
    renderSkills('/skills/release');
    const name = await screen.findByLabelText('Name');
    fireEvent.change(name, { target: { value: 'my skill!' } });
    expect(screen.getByText('Not allowed in a name: ␣ !')).toBeInTheDocument();
    expect(name).toHaveAttribute('aria-invalid', 'true');
    fireEvent.change(name, { target: { value: 'LINT' } });
    expect(screen.getByText('You already have a skill with this name.')).toBeInTheDocument();
    fireEvent.change(name, { target: { value: 'gis-review' } });
    expect(screen.getByText('Saved under this name, it replaces the skill that comes with the app.')).toBeInTheDocument();
    fireEvent.change(name, { target: { value: 'tiles' } });
    expect(screen.getByText('Saved under this name, it replaces the skill from the plugin gis-kit.')).toBeInTheDocument();
  });

  it('deletes after a confirm that lists every file it takes, and goes back to the list', async () => {
    renderSkills('/skills/release');
    const base = core.skills[0].sha256;
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Delete the skill release?')).toBeInTheDocument();
    expect(dialog()).toHaveTextContent('Its folder is deleted from this computer, with every file in it:');
    expect(dialog()).toHaveTextContent('• ⁨SKILL.md⁩');
    expect(dialog()).toHaveTextContent('• ⁨references/steps.md⁩');
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(where()).toBe('/skills'));
    expect(sent(MessageType.DELETE_NATIVE_SKILL)).toEqual([{ name: 'release', baseDigest: base }]);
  });

  it('keeps the skill when the delete is cancelled', async () => {
    renderSkills('/skills/release');
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel' }));
    expect(sent(MessageType.DELETE_NATIVE_SKILL)).toEqual([]);
    expect(where()).toBe('/skills/release');
  });

  it("opens the app's skill read-only with Customize, which saves your copy under its name; Restore brings it back", async () => {
    renderSkills('/skills/gis-review');
    expect(await screen.findByText(/This skill comes with the app and is shown as it is/)).toBeInTheDocument();
    expect(screen.getByLabelText('Description')).toHaveAttribute('readonly');
    expect(checkbox('Show it as a / command')).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'New file' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Customize' }));
    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_SKILL)).toEqual([{ name: 'gis-review', raw: core.hidden['gis-review'].text }]));
    expect(await screen.findByText("Your copy is saved and replaces the app's skill.")).toBeInTheDocument();
    expect(screen.getByText('Your copy replaces the skill that comes with the app.')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: "Restore the app's version" }));
    expect(await screen.findByText("Restore the app's gis-review?")).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Restore' }));
    expect(await screen.findByText('The skill that comes with the app is back.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Customize' })).toBeInTheDocument();
  });

  it("duplicates a plugin's skill as your own under a free name and opens the copy", async () => {
    renderSkills('/skills/tiles');
    fireEvent.click(await screen.findByRole('button', { name: 'Duplicate as your own' }));
    await waitFor(() => expect(where()).toBe('/skills/tiles-copy'));
    expect(sent(MessageType.CREATE_NATIVE_SKILL)[0]).toMatchObject({ name: 'tiles-copy', description: 'Does tiles work', instructions: 'Do tiles.' });
    expect(await screen.findByText('A copy of tiles, saved.')).toBeInTheDocument();
  });

  it('copies the text files with a copy and names the ones the app does not open', async () => {
    core.skills[0] = {
      ...core.skills[0],
      files: [...core.skills[0].files, { path: 'scripts/tool.bin', bytes: 2048, text: false, tooLarge: false, sha256: 'bin' }],
    };
    renderSkills('/skills/release');
    fireEvent.click(await screen.findByRole('button', { name: 'Duplicate' }));
    await waitFor(() => expect(where()).toBe('/skills/release-copy'));
    expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)).toEqual([{ name: 'release-copy', path: 'references/steps.md', content: '1. Tag' }]);
    expect(await screen.findByText('A copy of release, saved. 1 file was not copied because the app does not open it: scripts/tool.bin.')).toBeInTheDocument();
  });

  it('opens a SKILL.md that does not load as its text, says why on its own line, and saves the text as it is', async () => {
    const text = '---\nname: broken\n---\nNo description.';
    core.skills = [...core.skills, skill('broken', { problem: 'frontmatter', enabled: false, text })];
    renderSkills('/skills/broken');
    const problem = await screen.findByText('This skill does not load. Fix it below.');
    expect(problem.closest('[data-skill-problem]')).toHaveTextContent(/must match the folder/);
    expect(screen.getByLabelText('SKILL.md text')).toHaveValue(text);
    const fixed = `---\nname: broken\ndescription: Fixed\n---\nNo description.`;
    fireEvent.change(screen.getByLabelText('SKILL.md text'), { target: { value: fixed } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_SKILL)[0]).toMatchObject({ name: 'broken', raw: fixed }));
  });

  it('turns a skill into its text and back while nothing is unsaved', async () => {
    renderSkills('/skills/release');
    fireEvent.click(await screen.findByRole('button', { name: 'Edit as text' }));
    expect(screen.getByLabelText('SKILL.md text')).toHaveValue(core.skills[0].text);
    fireEvent.change(screen.getByLabelText('SKILL.md text'), { target: { value: 'changed' } });
    expect(screen.getByRole('button', { name: 'Back to the form' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Back to the form' })).toHaveAttribute('title', 'Save or discard your changes first.');
    fireEvent.click(screen.getByRole('button', { name: 'Discard changes' }));
    fireEvent.click(screen.getByRole('button', { name: 'Back to the form' }));
    expect(screen.getByLabelText('Name')).toHaveValue('release');
  });

  it('asks before Back leaves unsaved changes, and stays when told to', async () => {
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Back to skills' }));
    expect(await screen.findByText('Leave without saving?')).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Stay' }));
    expect(where()).toBe('/skills/release');
    fireEvent.click(screen.getByRole('button', { name: 'Back to skills' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Leave' }));
    await waitFor(() => expect(where()).toBe('/skills'));
  });

  it('keeps unsaved changes for the next editor when the window moves away without asking', async () => {
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Go to a chat' }));
    expect(await screen.findByText('A chat')).toBeInTheDocument();
    cleanup();
    renderSkills('/skills/release');
    expect(await screen.findByText('Your unsaved changes from before are back.')).toBeInTheDocument();
    expect(screen.getByLabelText('Description')).toHaveValue('Mine');
  });
});

describe('a new skill', () => {
  it('opens on the location state under a free name, says files come after the first save, and opens the saved skill', async () => {
    core.skills = [...core.skills, skill('new-skill')];
    renderSkills('/skills', { newSkill: true });
    expect(await screen.findByRole('heading', { level: 2, name: 'New skill' })).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('new-skill-2');
    expect(screen.getByText('Not saved yet')).toBeInTheDocument();
    expect(screen.getByText('Save the skill first; then you can add files to it.')).toBeInTheDocument();
    expect(screen.getByText('The folder and its SKILL.md are written when you save.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try it' })).toBeDisabled();
    expect(screen.getByText('Save the skill first.')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('Name'), { target: { value: 'tag' } });
    fireEvent.change(screen.getByLabelText('Description'), { target: { value: 'Tags a release' } });
    fireEvent.change(screen.getByLabelText('Instructions'), { target: { value: 'Tag $ARGUMENTS.' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create skill' }));
    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_SKILL)).toEqual([{
      name: 'tag', description: 'Tags a release', instructions: 'Tag $ARGUMENTS.',
      modelInvocable: true, userInvocable: true, argumentHint: null, allowedTools: [],
    }]));
    await waitFor(() => expect(where()).toBe('/skills/tag'));
    expect(await screen.findByText('Skill created.')).toBeInTheDocument();
    // The saved skill opens from what the save answered, without asking again.
    expect(sent(MessageType.GET_NATIVE_SKILL)).toEqual([]);
    expect(screen.getByRole('button', { name: 'New file' })).toBeInTheDocument();
  });

  it('shows a refusal under the field it names and stays', async () => {
    core.refuse = '[field name] A skill name uses letters, digits, - and _.';
    renderSkills('/skills', { newSkill: true });
    fireEvent.click(await screen.findByRole('button', { name: 'Create skill' }));
    expect(await screen.findByText('A skill name uses letters, digits, - and _.')).toHaveAttribute('data-field-error', 'name');
    expect(where()).toBe('/skills');
  });
});

describe('Try it', () => {
  it('starts a new built-in chat with /name in the composer', async () => {
    renderSkills('/skills/release');
    expect(await screen.findByText('Opens a new built-in chat with /release in the message box. Nothing is sent.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Try it' }));
    expect(tryIt.start).toHaveBeenCalledWith('release');
  });

  it.each([
    ['notBuiltIn', 'Try it opens a built-in chat. Choose the built-in agent in Settings › Agents & models.'],
    ['noProject', 'Open a project first.'],
  ] as const)('is off with its reason when the new chat cannot be built-in (%s)', async (block, reason) => {
    tryIt.block = block;
    renderSkills('/skills/release');
    expect(await screen.findByText(reason)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try it' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Try it' })).toHaveAccessibleDescription(reason);
  });

  it('is off while there are unsaved changes, for a skill that is off, and for one with no / command', async () => {
    core.skills = [...core.skills, skill('quiet', { enabled: false }), skill('helper', { userInvocable: false })];
    renderSkills('/skills/release');
    fireEvent.change(await screen.findByLabelText('Description'), { target: { value: 'Mine' } });
    expect(screen.getByRole('button', { name: 'Try it' })).toBeDisabled();
    expect(screen.getByText('Save your changes first: Try it uses the saved skill.')).toBeInTheDocument();
    cleanup();
    resetEditorMemories();
    renderSkills('/skills/quiet');
    expect(await screen.findByText('Turn the skill on first, on the list of skills.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try it' })).toBeDisabled();
    cleanup();
    renderSkills('/skills/helper');
    expect(await screen.findByText('This skill has no / command to try.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try it' })).toBeDisabled();
  });
});

describe('a draft with the model, on a new skill', () => {
  const describeIt = (words = 'Tags and publishes a release') => {
    fireEvent.change(screen.getByLabelText('Describe it in a sentence or two'), { target: { value: words } });
    fireEvent.click(screen.getByRole('button', { name: 'Draft' }));
  };
  const DRAFT = { name: 'release-tagger', description: 'Tag a release', instructions: 'Tag $ARGUMENTS.', argumentHint: '<version>' };

  it('fills the empty fields and the offered name, saving nothing', async () => {
    core.draft = DRAFT;
    renderSkills('/skills', { newSkill: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('The fields are filled from the draft. Read them, change what you like, then save.')).toBeInTheDocument();
    expect(bridge.send).toHaveBeenCalledWith(MessageType.WRITE_NATIVE_SKILL_DRAFT, { text: 'Tags and publishes a release' }, { timeout: DRAFT_TIMEOUT_MS });
    expect(screen.getByLabelText('Name')).toHaveValue('release-tagger');
    expect(screen.getByLabelText('Description')).toHaveValue('Tag a release');
    expect(screen.getByLabelText('Instructions')).toHaveValue('Tag $ARGUMENTS.');
    expect(screen.getByLabelText('Argument hint')).toHaveValue('<version>');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(sent(MessageType.CREATE_NATIVE_SKILL)).toEqual([]);
  });

  it('takes a free name when the drafted one is taken', async () => {
    core.draft = { ...DRAFT, name: 'release' };
    renderSkills('/skills', { newSkill: true });
    await screen.findByLabelText('Name');
    describeIt();
    await waitFor(() => expect(screen.getByLabelText('Name')).toHaveValue('release-2'));
  });

  it('asks before replacing fields the user wrote; Keep mine still fills the empty ones and keeps the name typed', async () => {
    core.draft = DRAFT;
    renderSkills('/skills', { newSkill: true });
    fireEvent.change(await screen.findByLabelText('Name'), { target: { value: 'mine' } });
    fireEvent.change(screen.getByLabelText('Description'), { target: { value: 'My words' } });
    describeIt();
    expect(await screen.findByText('Replace what you wrote?')).toBeInTheDocument();
    expect(dialog()).toHaveTextContent('The draft has its own Description.');
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Keep mine' }));
    await waitFor(() => expect(screen.getByLabelText('Instructions')).toHaveValue('Tag $ARGUMENTS.'));
    expect(screen.getByLabelText('Description')).toHaveValue('My words');
    expect(screen.getByLabelText('Name')).toHaveValue('mine');

    describeIt();
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(screen.getByLabelText('Description')).toHaveValue('Tag a release'));
  });

  it("shows the core's refusal under the box and fills nothing", async () => {
    core.draft = new Error('No model is set up. Choose one in Settings › Agents & models.');
    renderSkills('/skills', { newSkill: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('No model is set up. Choose one in Settings › Agents & models.')).toHaveAttribute('data-draft-error');
    expect(screen.getByLabelText('Description')).toHaveValue('');
  });

  it('shows that it is working, and Cancel ignores the answer that comes late', async () => {
    let answer: (draft: Draft) => void = () => {};
    core.draft = new Promise<Draft>((resolve) => { answer = resolve; });
    renderSkills('/skills', { newSkill: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('The model is writing a draft...')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByText('The model is writing a draft...')).toBeNull();
    await act(async () => { answer(DRAFT); });
    expect(screen.getByLabelText('Description')).toHaveValue('');
    expect(screen.getByLabelText('Name')).toHaveValue('new-skill');
    expect(document.querySelector('[data-draft-note]')).toBeNull();
  });

  it('is offered only on a new skill', async () => {
    renderSkills('/skills/release');
    await screen.findByLabelText('Name');
    expect(document.querySelector('[data-draft-box]')).toBeNull();
  });
});
