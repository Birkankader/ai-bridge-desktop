import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import { SettingKey, UiDirection } from '@/types/settings';

// ---------------------------------------------------------------------------
// Mocks: SettingsContext owns uiLanguage AND uiDirection (our own GUI keys),
// while ClaudeSettingsContext owns the official-schema keys the page also edits
// (language, respectGitignore). Child rows unrelated to the language↔RTL
// auto-sync are stubbed.
// ---------------------------------------------------------------------------

const updateSettingMock = vi.fn();
const resetToGlobalMock = vi.fn();
const updateSettingWithScopeMock = vi.fn();
const updateClaudeSettingMock = vi.fn();

let mockScope: 'global' | 'project' = 'global';
let mockScopeSettings: Record<string, unknown> = {};
let mockClaudeScopeSettings: Record<string, unknown> = {};
let mockWorkingDirectory = '/project-a';

vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => ({ workingDirectory: mockWorkingDirectory }),
}));

vi.mock('@/contexts/SettingsContext', () => ({
  // Rows read project-override info through this; null = nothing overridden.
  useSettingsOrNull: () => null,
  useSettings: () => ({
    scopeSettings: mockScopeSettings,
    // Rows that decide behaviour read the merged values, not the scope
    // being edited (#359). Same object here: this suite is about what the
    // screen writes, not about merging.
    settings: mockScopeSettings,
    updateSetting: updateSettingMock,
    scope: mockScope,
    resetToGlobal: resetToGlobalMock,
    updateSettingWithScope: updateSettingWithScopeMock,
  }),
}));

vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  // Rows read project-override info through this; null = nothing overridden.
  useClaudeSettingsOrNull: () => null,
  useClaudeSettings: () => ({
    scopeSettings: mockClaudeScopeSettings,
    updateSetting: updateClaudeSettingMock,
    scope: mockScope,
  }),
}));

// Rows that pull in unrelated contexts (bridge, IDE detection, …) are stubbed:
// this suite is about which store each setting is written to.
vi.mock('../ChatPaginationRow', () => ({ ChatPaginationRow: () => null }));
// The behaviour page also holds the permission rows and the notification sound;
// this suite is about which store each chat setting is written to.
vi.mock('../../Permissions/DefaultModeRow', () => ({ DefaultModeRow: () => null }));
vi.mock('../../Permissions/DisableBypassRow', () => ({ DisableBypassRow: () => null }));
vi.mock('../../Notifications/NotificationSoundRow', () => ({ NotificationSoundRow: () => null }));
// FileSuggestionRow reads useClaudeSettings (fileSuggestion is a native key)
// and asks the backend for its state; not what this suite checks.
vi.mock('../FileSuggestionRow', () => ({ FileSuggestionRow: () => null }));
vi.mock('../../SettingsSearch', () => ({ useSettingsSearch: () => ({ target: null }) }));

import { UiLanguageRow } from '../../Appearance/UiLanguageRow';
import { CategoryPage } from '../../CategoryPage';
import { categoryById } from '../../catalog';

/** The Behaviour page as settings renders it, keyed by scope and project. */
const ChatPage = () => <CategoryPage category={categoryById('behaviour')} />;

beforeEach(() => {
  updateSettingMock.mockReset();
  resetToGlobalMock.mockReset();
  updateSettingWithScopeMock.mockReset();
  updateClaudeSettingMock.mockReset();
  mockScope = 'global';
  mockScopeSettings = {};
  mockClaudeScopeSettings = {};
  mockWorkingDirectory = '/project-a';
});

const getTrigger = () => screen.getByRole('button', { name: 'Interface language' }) as HTMLButtonElement;

function selectLanguage(label: string) {
  fireEvent.click(getTrigger());
  fireEvent.click(screen.getByRole('option', { name: label }));
}

describe('UiLanguageRow — interface language ↔ RTL auto-sync', () => {
  it('LTR → RTL: switching to a RTL language turns uiDirection on', () => {
    mockScopeSettings = { uiLanguage: 'english' };
    render(<UiLanguageRow />);

    selectLanguage('فارسی'); // persian

    expect(updateSettingWithScopeMock).toHaveBeenCalledTimes(1);
    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.UI_DIRECTION, UiDirection.RTL, 'global');
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'persian');
  });

  it('RTL → LTR: switching to a LTR language turns uiDirection off', () => {
    mockScopeSettings = { uiLanguage: 'arabic' };
    render(<UiLanguageRow />);

    selectLanguage('English');

    expect(updateSettingWithScopeMock).toHaveBeenCalledTimes(1);
    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.UI_DIRECTION, UiDirection.LTR, 'global');
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'english');
  });

  it('LTR → LTR: uiDirection is left untouched', () => {
    mockScopeSettings = { uiLanguage: 'english' };
    render(<UiLanguageRow />);

    selectLanguage('Deutsch'); // german

    expect(updateSettingWithScopeMock).not.toHaveBeenCalled();
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'german');
  });

  it('RTL → RTL: uiDirection is left untouched', () => {
    mockScopeSettings = { uiLanguage: 'persian' };
    render(<UiLanguageRow />);

    selectLanguage('العربية'); // arabic

    expect(updateSettingWithScopeMock).not.toHaveBeenCalled();
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'arabic');
  });

  it('NOT_SET → RTL: NOT_SET (project scope inheriting global LTR) is treated as LTR, so selecting a RTL language still turns uiDirection on', () => {
    mockScope = 'project';
    mockScopeSettings = {}; // rawUiLanguage undefined + scope 'project' => NOT_SET

    render(<UiLanguageRow />);

    selectLanguage('فارسی'); // persian

    expect(updateSettingWithScopeMock).toHaveBeenCalledTimes(1);
    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.UI_DIRECTION, UiDirection.RTL, 'global');
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'persian');
  });

  it('NOT_SET → LTR: NOT_SET (project scope inheriting global LTR) to a LTR language leaves uiDirection untouched', () => {
    mockScope = 'project';
    mockScopeSettings = {}; // rawUiLanguage undefined + scope 'project' => NOT_SET

    render(<UiLanguageRow />);

    selectLanguage('Deutsch'); // german

    expect(updateSettingWithScopeMock).not.toHaveBeenCalled();
    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'german');
  });

  it('choosing "Not set" resets to global instead of touching uiDirection', () => {
    mockScope = 'project';
    mockScopeSettings = { uiLanguage: 'persian' };
    render(<UiLanguageRow />);

    fireEvent.click(getTrigger());
    fireEvent.click(screen.getByRole('option', { name: /Not set/i }));

    expect(resetToGlobalMock).toHaveBeenCalledWith('uiLanguage');
    expect(updateSettingWithScopeMock).not.toHaveBeenCalled();
    expect(updateSettingMock).not.toHaveBeenCalled();
  });
});

// Which store a setting is written to is decided by the official Claude Code
// schema: keys in it must go to ~/.claude/settings.json so the CLI reads them,
// keys outside it must stay in our app settings so the native file is not
// polluted. Both directions were once wrong, so they are pinned here.
describe('Chat page — settings are written to the correct store', () => {
  it('clears a response-language override through the native store', async () => {
    mockClaudeScopeSettings = { language: 'English' };
    render(<ChatPage />);
    fireEvent.change(screen.getByRole('textbox', { name: 'Response language' }), { target: { value: '' } });
    await act(async () => fireEvent.blur(screen.getByRole('textbox', { name: 'Response language' })));
    expect(updateClaudeSettingMock).toHaveBeenCalledWith('language', null);
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });

  it('shows an app-setting save failure in its own row and retries with the same scope', async () => {
    mockScope = 'project';
    updateSettingWithScopeMock.mockRejectedValueOnce(new Error('Disk full')).mockResolvedValue(undefined);
    render(<ChatPage />);
    await act(async () => fireEvent.click(screen.getByRole('switch', { name: /Enter To Send/i })));
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save');
    expect(screen.getByRole('switch', { name: /Enter To Send/i })).toBeChecked();
    await act(async () => fireEvent.click(screen.getByRole('button', { name: /Retry saving Use.*Enter To Send/i })));
    expect(updateSettingWithScopeMock).toHaveBeenNthCalledWith(2, SettingKey.USE_CTRL_ENTER_TO_SEND, true, 'project', { throwOnError: true });
    expect(screen.getByRole('status')).toHaveTextContent('Saved');
  });

  it('does not show a pending old-project draft in the next project', async () => {
    const view = render(<ChatPage />);
    fireEvent.change(screen.getByRole('textbox', { name: 'Response language' }), { target: { value: 'Turkish' } });
    mockWorkingDirectory = '/project-b';
    mockClaudeScopeSettings = { language: 'French' };
    await act(async () => view.rerender(<ChatPage />));
    expect(screen.getByRole('textbox', { name: 'Response language' })).toHaveValue('French');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
    expect(updateClaudeSettingMock).toHaveBeenCalledExactlyOnceWith('language', 'Turkish');
  });

  it('shows auto-resume enabled when unset and lets the user save an opt-out', async () => {
    render(<ChatPage />);
    const toggle = screen.getByRole('switch', { name: /Auto-resume on usage limit/i });
    expect(toggle).toBeChecked();
    await act(async () => fireEvent.click(toggle));
    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.AUTO_RESUME_ON_LIMIT, false, 'global', { throwOnError: true });
    expect(updateClaudeSettingMock).not.toHaveBeenCalled();
  });

  it('updates auto-resume immediately without a sponsor account or bridge', async () => {
    mockScopeSettings = { autoResumeOnLimit: false };
    render(<ChatPage />);

    expect(screen.getByRole('switch', { name: /Auto-resume on usage limit/i })).not.toBeChecked();
    await act(async () => fireEvent.click(screen.getByRole('switch', { name: /Auto-resume on usage limit/i })));

    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.AUTO_RESUME_ON_LIMIT, true, 'global', { throwOnError: true });
    expect(updateClaudeSettingMock).not.toHaveBeenCalled();
  });

  it('writes Claude\'s response language to the NATIVE store (official `language` key)', async () => {
    mockClaudeScopeSettings = { language: 'english' };
    render(<ChatPage />);

    fireEvent.change(screen.getByRole('textbox', { name: 'Response language' }), {
      target: { value: 'korean' },
    });
    expect(updateClaudeSettingMock).not.toHaveBeenCalled();
    await act(async () => fireEvent.blur(screen.getByRole('textbox', { name: 'Response language' })));

    expect(updateClaudeSettingMock).toHaveBeenCalledWith('language', 'korean');
    // Never the app store — that would leave the CLI unable to read it.
    expect(updateSettingMock).not.toHaveBeenCalled();
  });

  it('writes the .gitignore toggle to the NATIVE store under the official `respectGitignore` name', async () => {
    mockClaudeScopeSettings = { respectGitignore: false };
    render(<ChatPage />);

    await act(async () => fireEvent.click(screen.getByRole('switch', { name: /gitignore/i })));

    expect(updateClaudeSettingMock).toHaveBeenCalledWith('respectGitignore', true);
    expect(updateSettingMock).not.toHaveBeenCalled();
  });

  it('keeps the GUI-only send-modifier toggle in the APP store', async () => {
    mockScopeSettings = { useCtrlEnterToSend: false };
    render(<ChatPage />);

    await act(async () => fireEvent.click(screen.getByRole('switch', { name: /Enter To Send/i })));

    expect(updateSettingWithScopeMock).toHaveBeenCalledWith(SettingKey.USE_CTRL_ENTER_TO_SEND, true, 'global', { throwOnError: true });
    // Never the native store — it is not an official Claude settings key.
    expect(updateClaudeSettingMock).not.toHaveBeenCalled();
  });
});
