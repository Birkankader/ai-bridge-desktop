import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, act } from '@testing-library/react';
import { chooseValue } from '@/components/Select/__tests__/choose';
import { SettingKey } from '@/types/settings';

// ---------------------------------------------------------------------------
// Mocks: SettingsContext owns uiLanguage (our own GUI key), while
// ClaudeSettingsContext owns the official-schema keys the page also edits
// (language, respectGitignore). Child rows unrelated to these are stubbed.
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
vi.mock('../ConcurrentChatsRow', () => ({ ConcurrentChatsRow: () => null }));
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
import { RespectGitignoreRow } from '../RespectGitignoreRow';
import { CategoryPage } from '../../CategoryPage';
import { categoryById } from '../../catalog';

/** The Chat page as settings renders it, keyed by scope and project. */
const ChatPage = () => <CategoryPage category={categoryById('chat')} />;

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

const getTrigger = () => screen.getByRole('combobox', { name: 'Interface language' }) as HTMLButtonElement;

function selectLanguage(label: string) {
  fireEvent.click(getTrigger());
  fireEvent.click(screen.getByRole('option', { name: label }));
}

describe('UiLanguageRow — interface language', () => {
  it('offers English and Turkish only', () => {
    mockScopeSettings = { uiLanguage: 'english' };
    render(<UiLanguageRow />);

    fireEvent.click(getTrigger());

    // The selected option also carries a check mark, so compare by contained text.
    const options = screen.getAllByRole('option');
    expect(options).toHaveLength(2);
    expect(options[0]).toHaveTextContent('English');
    expect(options[1]).toHaveTextContent('Türkçe');
  });

  it('shows Türkçe while no interface language is set', () => {
    mockScopeSettings = { uiLanguage: null };
    render(<UiLanguageRow />);
    expect(getTrigger()).toHaveTextContent('Türkçe');
  });

  it('saves the chosen language and nothing else', () => {
    mockScopeSettings = { uiLanguage: 'english' };
    render(<UiLanguageRow />);

    selectLanguage('Türkçe');

    expect(updateSettingMock).toHaveBeenCalledWith('uiLanguage', 'turkish');
    expect(updateSettingWithScopeMock).not.toHaveBeenCalled();
  });

  it('gives a project the language of all projects back', () => {
    mockScope = 'project';
    mockScopeSettings = { uiLanguage: 'turkish' };
    render(<UiLanguageRow />);

    fireEvent.click(getTrigger());
    fireEvent.click(screen.getByRole('option', { name: 'Same as all projects' }));

    expect(resetToGlobalMock).toHaveBeenCalledWith('uiLanguage');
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
    chooseValue(screen.getByRole('combobox', { name: /Enter To Send/i }), 'on');
    await act(async () => {});
    expect(screen.getByRole('alert')).toHaveTextContent('Could not save');
    expect(screen.getByRole('combobox', { name: /Enter To Send/i })).toHaveValue('on');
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

  it('names Türkçe as the response language while none is set', () => {
    mockClaudeScopeSettings = {};
    render(<ChatPage />);
    const field = screen.getByRole('textbox', { name: 'Response language' });
    expect(field).toHaveValue('');
    expect(field).toHaveAttribute('placeholder', 'Türkçe');
  });

  it('has no switches for what is always on', () => {
    render(<ChatPage />);
    expect(screen.queryByRole('switch', { name: /Auto-resume on usage limit/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('switch', { name: /Offer a new chat/i })).not.toBeInTheDocument();
    expect(screen.queryByRole('switch', { name: /Disable bypass mode/i })).not.toBeInTheDocument();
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
    // Only Claude Code reads it, so it is on Claude Code's own tab.
    render(<RespectGitignoreRow />);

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
