import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { ChatHarnessContext } from '@/hooks/useChatHarness';

const provider = vi.hoisted(() => ({ value: { hasApiKey: true, endpoint: 'http://x', model: 'm' } as Record<string, unknown> | undefined }));
const settings = vi.hoisted(() => ({ chatWithoutFolder: false, isLoading: true, settings: {} }));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => settings }));

const capabilities = vi.hoisted(() => ({ attachments: false }));

vi.mock('@/pages/SettingsPage/Model/useNativeProvider', () => ({ useNativeProvider: () => ({ data: provider.value }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ workingDirectory: '/work/app', inputMode: 'ask_before_edit' }) }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { capabilities: { attachments: capabilities.attachments } } } } }) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ appendMessage: vi.fn() }) }));
vi.mock('@/router', async (importOriginal) => ({ ...(await importOriginal<typeof import('@/router')>()), Route: { SETTINGS_MODEL: 'settings/model' } }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

import { EmptyState } from '../EmptyState';

afterEach(() => {
  settings.chatWithoutFolder = false;
  cleanup();
});

function mount(harness: 'native' | 'claude' = 'native') {
  return render(<ChatHarnessContext.Provider value={harness}><EmptyState /></ChatHarnessContext.Provider>);
}

describe('the welcome screen', () => {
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
    expect(setup.className).toContain('px-5');
    provider.value = { hasApiKey: true, endpoint: 'http://x', model: 'm' };
  });

  it('asks for nothing once the agent is connected', () => {
    mount();
    expect(screen.queryByRole('button', { name: 'Set up the built-in agent' })).toBeNull();
  });
});
