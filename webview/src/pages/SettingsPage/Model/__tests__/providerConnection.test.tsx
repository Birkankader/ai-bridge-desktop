import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { NativeProtocolRow } from '../NativeProtocolRow';
import { NativeEndpointRow } from '../NativeEndpointRow';
import { NativeProviderPresetRow } from '../NativeProviderPresetRow';
import { NativeProviderTestRow } from '../NativeProviderTestRow';
import { providerOf } from '../providerPresets';

const hoisted = vi.hoisted(() => ({
  data: {} as Record<string, unknown>,
  update: vi.fn(),
}));

vi.mock('../useNativeProvider', () => ({
  useNativeProvider: () => ({ data: hoisted.data, dataUpdatedAt: 1, update: hoisted.update, test: vi.fn() }),
}));

const choose = async (label: string, option: string) => {
  fireEvent.click(screen.getByRole('combobox', { name: label }));
  fireEvent.click(await screen.findByRole('option', { name: option }));
};

beforeEach(() => {
  hoisted.data = { id: 'default', protocol: 'openai_chat_completions', endpoint: '', model: '', hasApiKey: false };
  hoisted.update.mockReset();
  hoisted.update.mockResolvedValue(undefined);
});

describe('protocol', () => {
  it('saves the choice', async () => {
    render(<NativeProtocolRow />);
    await choose('Protocol', 'Anthropic Messages');
    expect(hoisted.update).toHaveBeenCalledWith({ protocol: 'anthropic_messages' });
  });

  it('shows the reason a save was refused', async () => {
    hoisted.update.mockRejectedValue(new Error('The key was not saved: locked'));
    render(<NativeProtocolRow />);
    await choose('Protocol', 'Anthropic Messages');
    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('The key was not saved: locked'));
    expect(screen.getByRole('button', { name: /Retry/ })).toBeInTheDocument();
  });
});

describe('endpoint', () => {
  it('describes and suggests the URL of the protocol in use', () => {
    render(<NativeEndpointRow />);
    expect(screen.getByLabelText('Endpoint URL')).toHaveAttribute('placeholder', 'https://api.openai.com/v1/chat/completions');
    expect(screen.getByText(/OpenAI Chat Completions URL/)).toBeInTheDocument();
  });

  it('warns while an Anthropic profile holds a URL it cannot use', () => {
    hoisted.data = { ...hoisted.data, protocol: 'anthropic_messages', endpoint: 'https://gateway.test/custom' };
    render(<NativeEndpointRow />);
    expect(screen.getByLabelText('Endpoint URL')).toHaveAttribute('placeholder', 'https://api.anthropic.com/v1/messages');
    expect(screen.getByText(/URL ending in \/messages/)).toBeInTheDocument();
  });
});

describe('provider', () => {
  it('reads the provider back from the protocol and URL', () => {
    expect(providerOf('anthropic_messages', 'https://api.anthropic.com/v1/messages')).toBe('anthropic');
    expect(providerOf('openai_chat_completions', 'https://openrouter.ai/api/v1/chat/completions')).toBe('openrouter');
    expect(providerOf('openai_chat_completions', 'https://gateway.test/v1/chat/completions')).toBe('custom');
    // The URL alone is not enough: the pair has to be what the provider documents.
    expect(providerOf('anthropic_messages', 'https://api.openai.com/v1/chat/completions')).toBe('custom');
  });

  it('sets the protocol and URL together and never the model or key', async () => {
    render(<NativeProviderPresetRow />);
    await choose('Provider', 'Anthropic');
    expect(hoisted.update).toHaveBeenCalledWith({ protocol: 'anthropic_messages', endpoint: 'https://api.anthropic.com/v1/messages' });
  });

  it('changes nothing when Custom is chosen', async () => {
    hoisted.data = { ...hoisted.data, endpoint: 'https://api.openai.com/v1/chat/completions' };
    render(<NativeProviderPresetRow />);
    await choose('Provider', 'Custom');
    expect(hoisted.update).not.toHaveBeenCalled();
    expect(screen.getByRole('combobox', { name: 'Provider' })).toHaveTextContent('Custom');
  });

  it('points out that a stored key stays with the profile', async () => {
    hoisted.data = { ...hoisted.data, hasApiKey: true };
    render(<NativeProviderPresetRow />);
    expect(screen.queryByText(/API key stays/)).toBeNull();
    await choose('Provider', 'DeepSeek');
    await act(async () => {});
    expect(screen.getByText(/API key stays/)).toBeInTheDocument();
  });
});

describe('test connection', () => {
  it('says what it is waiting for instead of only being disabled', () => {
    const { rerender } = render(<NativeProviderTestRow />);
    expect(screen.getByRole('button', { name: 'Test connection' })).toBeDisabled();
    expect(screen.getByText('Enter the endpoint URL first.')).toBeInTheDocument();

    hoisted.data = { ...hoisted.data, endpoint: 'https://gateway.test/v1/chat/completions' };
    rerender(<NativeProviderTestRow />);
    expect(screen.getByText('Enter the model first.')).toBeInTheDocument();

    hoisted.data = { ...hoisted.data, model: 'm' };
    rerender(<NativeProviderTestRow />);
    expect(screen.getByRole('button', { name: 'Test connection' })).toBeEnabled();
  });
});
