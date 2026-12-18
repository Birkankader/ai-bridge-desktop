import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { ChatHarnessContext } from '@/hooks/useChatHarness';

const provider = vi.hoisted(() => ({ value: { hasApiKey: true, endpoint: 'http://x', model: 'm' } as Record<string, unknown> | undefined }));
const settings = vi.hoisted(() => ({ chatWithoutFolder: false, projectError: '', isLoading: true, settings: {} }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => settings }));

const capabilities = vi.hoisted(() => ({ attachments: false }));

vi.mock('@/pages/SettingsPage/Model/useNativeProvider', () => ({ useNativeProvider: () => ({ data: provider.value }) }));
const session = vi.hoisted(() => ({ sessions: [] as unknown[], setInputMode: vi.fn() }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({
    workingDirectory: '/work/app', inputMode: 'ask_before_edit', sessions: session.sessions,
    availableModes: ['ask_before_edit', 'plan', 'bypass'], setInputMode: session.setInputMode,
  }),
}));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { capabilities: { attachments: capabilities.attachments } } } } }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ appendMessage: vi.fn() }), useChatNativeModelOrNull: () => null }));
vi.mock('@/router', async (importOriginal) => ({ ...(await importOriginal<typeof import('@/router')>()), Route: { SETTINGS_MODEL: 'settings/model' } }));
const openSettingsAt = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt }));
vi.mock('@/components/NativeSetup/NativeSetupWizard', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/components/NativeSetup/NativeSetupWizard')>()),
  NativeSetupWizard: ({ onClose }: { onClose: () => void }) => <button type="button" onClick={onClose}>Setup wizard</button>,
}));
const openGuide = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openGuide', () => ({ openGuide }));

import { resetGettingStartedForTests } from '@/components/GettingStarted/gettingStartedStore';
import { EmptyState } from '../EmptyState';

afterEach(() => {
  settings.chatWithoutFolder = false;
  settings.projectError = '';
  settings.isLoading = true;
  session.sessions = [];
  session.setInputMode.mockClear();
  localStorage.clear();
  resetGettingStartedForTests();
  cleanup();
});

function mount(harness: 'native' | 'claude' = 'native') {
  return render(<ChatHarnessContext.Provider value={harness}><EmptyState /></ChatHarnessContext.Provider>);
}

describe('the welcome screen', () => {
  it('hides project actions when the restored folder is inaccessible', () => {
    settings.projectError = 'Folder missing';
    settings.isLoading = false;
    mount();
    expect(screen.queryByRole('button', { name: 'Explain this project' })).toBeNull();
  });

  it('opens a conversation without project starters or the working directory', () => {
    settings.chatWithoutFolder = true;
    mount();
    expect(screen.getByText('What would you like to talk about?')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Explain this project' })).toBeNull();
    expect(screen.queryByTitle('/work/app')).toBeNull();
  });

  it('does not promise a paperclip the agent does not have', () => {
    capabilities.attachments = false;
    mount();
    expect(screen.getByText('Describe your task or type / for commands.')).toBeInTheDocument();
    expect(screen.queryByText(/paperclip/)).toBeNull();
  });

  it('mentions attaching a file only when attachments really work', () => {
    capabilities.attachments = true;
    mount();
    expect(screen.getByText(/attach a file with the paperclip/)).toBeInTheDocument();
    capabilities.attachments = false;
  });

  it('makes setting up the agent the main action when nothing is configured', () => {
    provider.value = { hasApiKey: false, endpoint: '', model: '' };
    mount();
    const setup = screen.getByRole('button', { name: 'Set up the built-in agent' });
    // The one action this screen asks for is the accent button, not a quiet chip.
    expect(setup.className).toContain('bg-accent-primary');
    expect(setup).toHaveAttribute('data-size', 'lg');
    provider.value = { hasApiKey: true, endpoint: 'http://x', model: 'm' };
  });

  it('opens the setup wizard again after it was closed, for the built-in agent only', () => {
    provider.value = { hasApiKey: false, endpoint: '', model: '' };
    settings.isLoading = false;
    (settings.settings as Record<string, unknown>).nativeSetupClosed = true;
    try {
      mount();
      expect(screen.queryByRole('button', { name: 'Setup wizard' })).toBeNull();
      fireEvent.click(screen.getByRole('button', { name: 'Set up the built-in agent' }));
      expect(screen.getByRole('button', { name: 'Setup wizard' })).toBeInTheDocument();
      expect(openSettingsAt).not.toHaveBeenCalled();
      cleanup();
      // The first getting-started step leads to the same place.
      mount();
      fireEvent.click(screen.getByRole('button', { name: /^Next: / }));
      expect(screen.getByRole('button', { name: 'Setup wizard' })).toBeInTheDocument();
      cleanup();
      // Another agent's chat has no wizard: Settings is where its connection is made.
      mount('claude');
      fireEvent.click(screen.getByRole('button', { name: 'Set up the built-in agent' }));
      expect(openSettingsAt).toHaveBeenCalledWith('settings/model');
    } finally {
      provider.value = { hasApiKey: true, endpoint: 'http://x', model: 'm' };
      settings.settings = {};
      openSettingsAt.mockClear();
    }
  });

  it('asks for nothing once the agent is connected', () => {
    mount();
    expect(screen.queryByRole('button', { name: 'Set up the built-in agent' })).toBeNull();
  });

  it('shows the getting-started list of the built-in agent once the settings have answered, with what is done ticked', () => {
    // Before the settings answer, the window cannot tell a project from the chat folder.
    mount();
    expect(screen.queryByRole('region', { name: 'Getting started' })).toBeNull();
    cleanup();

    settings.isLoading = false;
    session.sessions = [{ id: 's1' }];
    mount();
    const list = screen.getByRole('region', { name: 'Getting started' });
    expect(list).toHaveTextContent('3 of 5');
    fireEvent.click(screen.getByRole('button', { name: 'Next: Ask for a plan before anything changes' }));
    expect(session.setInputMode).toHaveBeenCalledWith('plan');
    cleanup();

    // Another agent has its own first steps.
    mount('claude');
    expect(screen.queryByRole('region', { name: 'Getting started' })).toBeNull();
  });

  it('does not tick the folder step in the folder of the chats without a project', () => {
    settings.isLoading = false;
    settings.chatWithoutFolder = true;
    mount();
    expect(screen.getByRole('region', { name: 'Getting started' })).toHaveTextContent('1 of 5');
  });

  it('leads to the guide, in a project and in a chat without one', () => {
    mount();
    fireEvent.click(screen.getByRole('button', { name: 'New here? Open the guide' }));
    expect(openGuide).toHaveBeenCalledTimes(1);
    cleanup();
    settings.chatWithoutFolder = true;
    mount();
    expect(screen.getByRole('button', { name: 'New here? Open the guide' })).toBeInTheDocument();
  });
});
