import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { OPEN_FILES_WITH_CUSTOM_VALUE, SettingKey } from '@/types/settings';
import { MessageType } from '@/shared';
import { GLOBAL_ONLY_SETTING_KEYS } from '@/utils/settingsScope';

/**
 * The settings that name a program for AI Bridge to run (cliPath, terminalApp,
 * openFilesWith, openFilesWithCustom, harnessPaths) belong to the global file: a
 * cloned repository must not choose what a click starts. On the "This project" tab
 * each of their controls is therefore read-only and shows the global value, under the
 * one-sentence note and a button to "All projects", where it can be changed. On
 * "All projects" nothing differs from any other row.
 */

let scope: 'global' | 'project';
let settings: Record<string, unknown>;
const updateSetting = vi.fn().mockResolvedValue(undefined);
const setScope = vi.fn();
const setClaudeScope = vi.fn();
const send = vi.fn();

vi.mock('@/contexts/SettingsContext', () => {
  const current = () => ({ settings, updateSetting, scope, setScope, ideAttached: false, ideProduct: '', overrides: [] as string[] });
  return { useSettings: current, useSettingsOrNull: current };
});
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettingsOrNull: () => ({ setScope: setClaudeScope, overrides: [] as string[] }),
}));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send }) }));

import { CliPathRow } from '../ClaudeCode/CliPathRow';
import { TerminalAppRow } from '../Editor/TerminalAppRow';
import { OpenFilesWithRow } from '../Editor/OpenFilesWithRow';
import { HarnessLocationField } from '../Harnesses/HarnessLocationField';

beforeEach(() => {
  scope = 'project';
  settings = {
    [SettingKey.CLI_PATH]: 'C:/tools/claude.exe',
    [SettingKey.TERMINAL_APP]: 'My Terminal',
    [SettingKey.OPEN_FILES_WITH]: OPEN_FILES_WITH_CUSTOM_VALUE,
    [SettingKey.OPEN_FILES_WITH_CUSTOM]: { path: 'C:/editors/ed.exe', arguments: '--goto %TARGET_PATH%' },
    [SettingKey.HARNESS_PATHS]: { opencode: 'C:/tools/opencode' },
  };
  updateSetting.mockClear();
  setScope.mockClear();
  setClaudeScope.mockClear();
  send.mockReset();
  send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_DETECTED_CLI_PATH) return { path: null };
    if (type === MessageType.GET_AVAILABLE_TERMINALS) return { terminals: [{ id: 'kitty', name: 'Kitty', path: '/k', isDefault: false }] };
    if (type === MessageType.GET_AVAILABLE_EDITORS) return { editors: [{ id: 'code', name: 'VS Code', path: '/c' }] };
    return {};
  });
});
afterEach(cleanup);

/** One global-only row, drawn, and the controls that edit its value. */
interface Case {
  key: string;
  render: () => void;
  /** Waits until the row has finished loading, then returns the controls that change the value. */
  controls: () => Promise<HTMLElement[]>;
  isReadOnly: (control: HTMLElement) => boolean;
}

const readOnlyAttr = (control: HTMLElement) => control.hasAttribute('readonly');
const disabled = (control: HTMLElement) => (control as HTMLButtonElement).disabled;

const CASES: Case[] = [
  {
    key: SettingKey.CLI_PATH,
    render: () => { render(<CliPathRow />); },
    controls: async () => [await screen.findByLabelText('CLI path')],
    isReadOnly: readOnlyAttr,
  },
  {
    key: SettingKey.TERMINAL_APP,
    render: () => { render(<TerminalAppRow />); },
    // The picker, and the box for a terminal that is not in the list (the saved one is not).
    controls: async () => [await screen.findByRole('combobox', { name: 'Terminal for Claude Code' }), await screen.findByLabelText('Custom...')],
    isReadOnly: (control) => (control.tagName === 'INPUT' ? readOnlyAttr(control) : disabled(control)),
  },
  {
    key: SettingKey.OPEN_FILES_WITH,
    render: () => { render(<OpenFilesWithRow />); },
    controls: async () => [await screen.findByRole('combobox', { name: 'Open files with' })],
    isReadOnly: disabled,
  },
  {
    key: SettingKey.OPEN_FILES_WITH_CUSTOM,
    render: () => { render(<OpenFilesWithRow />); },
    controls: async () => [
      await screen.findByPlaceholderText('Path to executable'),
      await screen.findByDisplayValue('--goto %TARGET_PATH%'),
      await screen.findByRole('button', { name: 'Choose…' }),
    ],
    isReadOnly: (control) => (control.tagName === 'INPUT' ? readOnlyAttr(control) : disabled(control)),
  },
  {
    key: SettingKey.HARNESS_PATHS,
    render: () => { render(<HarnessLocationField harness="opencode" onSaved={vi.fn()} />); },
    controls: async () => [screen.getByLabelText('Location')],
    isReadOnly: readOnlyAttr,
  },
];

/**
 * Global-only settings whose row has no read-only state: "This project" draws only what a project
 * can hold (perProject.ts), so the row is never on it. Their tests are in About/__tests__
 * (UpdatesRows, UpdateChannelRow, KeepAwakeRow, KeepScreenAwakeRow) and Appearance/__tests__
 * (AutoTextLanguageRow).
 */
const NEVER_ON_THE_PROJECT_TAB: string[] = [
  SettingKey.CHECK_FOR_UPDATES_ON_START,
  SettingKey.AUTO_INSTALL_UPDATES,
  SettingKey.UPDATE_CHANNEL,
  SettingKey.KEEP_AWAKE,
  SettingKey.KEEP_SCREEN_AWAKE,
  SettingKey.AUTO_TEXT_LANGUAGE,
];

/**
 * A panel on a page without the scope tabs that always writes the global value: a person's keys are
 * not a program a project could choose. Its test is in Behaviour/__tests__/ShortcutsPanel.test.tsx.
 */
const ALWAYS_WRITES_GLOBAL: string[] = [SettingKey.SHORTCUTS];

/**
 * A switch of the person's own interface that stays editable on either tab, because it is the way
 * back to the classic interface from the redesigned one; SettingsContext saves it to the global
 * scope from the project tab too (SettingsContext.globalOnly.test.tsx).
 */
const PERSONAL_SWITCH_ON_EITHER_TAB: string[] = [SettingKey.LEDGER_VIEW];

/** No row at all: the first-run setup writes this mark, to the global scope, when it closes. */
const NO_ROW: string[] = [SettingKey.NATIVE_SETUP_CLOSED];

it('covers every setting the app treats as global-only', () => {
  expect([...CASES.map((c) => c.key), ...NEVER_ON_THE_PROJECT_TAB, ...ALWAYS_WRITES_GLOBAL, ...PERSONAL_SWITCH_ON_EITHER_TAB, ...NO_ROW].sort()).toEqual([...GLOBAL_ONLY_SETTING_KEYS].sort());
});

describe.each(CASES)('$key', (row) => {
  describe('on the "This project" tab', () => {
    it('is read-only, and says why', async () => {
      row.render();
      const controls = await row.controls();

      for (const control of controls) expect(row.isReadOnly(control)).toBe(true);
      expect(screen.getByTestId('global-only-note')).toHaveTextContent(
        'Applies to all projects: a project cannot choose a program for AI Bridge to run.',
      );
    });

    it('shows the global value, and writes nothing even when an edit gets through', async () => {
      row.render();
      const controls = await row.controls();
      const field = controls.find((c) => c.tagName === 'INPUT');
      if (field) {
        const shown = (field as HTMLInputElement).value;
        expect(shown).not.toBe('');
        fireEvent.change(field, { target: { value: `${shown}-edited` } });
        fireEvent.blur(field);
        expect((field as HTMLInputElement).value).toBe(shown);
      }
      expect(updateSetting).not.toHaveBeenCalled();
    });

    it('offers a way to the "All projects" tab, which switches both settings stores', async () => {
      row.render();
      await row.controls();

      fireEvent.click(within(screen.getByTestId('global-only-note')).getByRole('button', { name: 'Edit in All projects' }));

      expect(setScope).toHaveBeenCalledWith('global');
      expect(setClaudeScope).toHaveBeenCalledWith('global');
    });
  });

  describe('on the "All projects" tab', () => {
    beforeEach(() => { scope = 'global'; });

    it('is editable, with no note and no switch', async () => {
      row.render();
      const controls = await row.controls();

      for (const control of controls) expect(row.isReadOnly(control)).toBe(false);
      expect(screen.queryByTestId('global-only-note')).not.toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'Edit in All projects' })).not.toBeInTheDocument();
    });
  });
});

describe('editing on the "All projects" tab still saves', () => {
  beforeEach(() => { scope = 'global'; });

  it('the CLI path', async () => {
    render(<CliPathRow />);
    fireEvent.change(await screen.findByLabelText('CLI path'), { target: { value: 'D:/claude.exe' } });
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.CLI_PATH, 'D:/claude.exe');
  });

  it('the terminal typed into the custom box', async () => {
    render(<TerminalAppRow />);
    fireEvent.change(await screen.findByLabelText('Custom...'), { target: { value: 'Other Term' } });
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.TERMINAL_APP, 'Other Term');
  });

  it('the custom editor path and arguments', async () => {
    render(<OpenFilesWithRow />);
    fireEvent.change(await screen.findByPlaceholderText('Path to executable'), { target: { value: 'D:/ed.exe' } });
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.OPEN_FILES_WITH_CUSTOM, { path: 'D:/ed.exe', arguments: '--goto %TARGET_PATH%' });
  });

  it('a harness location, when the field loses focus', async () => {
    const onSaved = vi.fn();
    render(<HarnessLocationField harness="opencode" onSaved={onSaved} />);
    const field = screen.getByLabelText('Location');
    fireEvent.change(field, { target: { value: ' D:/oc ' } });
    fireEvent.blur(field);
    await waitFor(() => expect(onSaved).toHaveBeenCalled());
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.HARNESS_PATHS, { opencode: 'D:/oc' });
  });
});
