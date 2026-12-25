import { afterEach, describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { i18n } from '@/i18n';
import type { ModelInfo } from '@/types/slashCommand';

const updateSettingMock = vi.fn();
let mockSettings: Record<string, unknown> = {};
let mockScopeSettings: Record<string, unknown> = {};
let mockScope = 'user';
let mockModels: ModelInfo[] = [];
let mockSessionModel: string | null = null;

vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({
    settings: mockSettings,
    scopeSettings: mockScopeSettings,
    updateSetting: updateSettingMock,
    scope: mockScope,
  }),
}));

vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({
    controlResponse: { response: { response: { models: mockModels } } },
  }),
}));

vi.mock('@/contexts/ChatStreamContext', () => ({
  useChatStreamContext: () => ({ sessionModel: mockSessionModel }),
}));

import { DefaultModeRow } from '../DefaultModeRow';

const AUTO_MODEL: ModelInfo = {
  value: 'sonnet',
  displayName: 'Sonnet',
  description: 'Sonnet',
  supportsAutoMode: true,
};
const NO_AUTO_MODEL: ModelInfo = {
  value: 'haiku',
  displayName: 'Haiku',
  description: 'Haiku',
  supportsAutoMode: false,
};

/**
 * Open the row's dropdown and read the labels it offers. The selected option
 * renders a trailing check marker, so compare on the label only.
 */
function openDefaultModeOptions(name = 'Starting mode of external agents'): string[] {
  fireEvent.click(screen.getByRole('combobox', { name }));
  return screen.getAllByRole('option').map((o) => (o.textContent ?? '').replace(/✓/g, '').trim());
}

beforeEach(() => {
  updateSettingMock.mockReset();
  mockSettings = {};
  mockScopeSettings = {};
  mockScope = 'user';
  mockModels = [AUTO_MODEL, NO_AUTO_MODEL];
  mockSessionModel = 'sonnet';
});

describe('DefaultModeRow — offers auto (#272)', () => {
  it('offers Auto mode when the current model supports it', () => {
    render(<DefaultModeRow />);
    expect(openDefaultModeOptions()).toContain('Auto mode');
  });

  it('hides Auto mode when the current model does not support it', () => {
    mockSessionModel = 'haiku';
    render(<DefaultModeRow />);
    expect(openDefaultModeOptions()).not.toContain('Auto mode');
  });

  it('hides Auto mode when admin policy disables it, even on a supporting model', () => {
    mockSettings = { permissions: { disableAutoMode: 'disable' } };
    render(<DefaultModeRow />);
    expect(openDefaultModeOptions()).not.toContain('Auto mode');
  });

  it('keeps Auto mode listed when it is the saved value but model info has not arrived', () => {
    // Empty catalog => availability unknown. A saved auto must stay listed,
    // otherwise the dropdown silently drops the user's stored value.
    mockModels = [];
    mockSessionModel = null;
    mockScopeSettings = { permissions: { defaultMode: 'auto' } };
    render(<DefaultModeRow />);
    expect(openDefaultModeOptions()).toContain('Auto mode');
  });

  it('persists Auto mode as the CLI defaultMode flag when picked', () => {
    render(<DefaultModeRow />);
    openDefaultModeOptions();
    fireEvent.click(screen.getByRole('option', { name: 'Auto mode' }));
    expect(updateSettingMock).toHaveBeenCalledWith(
      'permissions',
      expect.objectContaining({ defaultMode: 'auto' }),
    );
  });
});

describe('DefaultModeRow: says whom it is for, in the words of the message box', () => {
  afterEach(() => i18n.changeLanguage('en'));

  it('names the agents that follow it and where a chat on AI Bridge picks its mode', () => {
    render(<DefaultModeRow />);
    expect(screen.getByText('Starting mode of external agents')).toBeInTheDocument();
    expect(screen.getByText(/Claude Code and the other external agents.*message box/)).toBeInTheDocument();
  });

  it('names its choices as the composer does, in the language on screen', async () => {
    await i18n.changeLanguage('tr');
    render(<DefaultModeRow />);
    const labels = openDefaultModeOptions('Harici ajanların başlangıç modu');
    expect(labels).toEqual(expect.arrayContaining(['Plan modu', 'Düzenlemeden önce sor', 'İzinleri atla']));
    expect(labels).not.toContain('Bypass permissions');
  });
});
