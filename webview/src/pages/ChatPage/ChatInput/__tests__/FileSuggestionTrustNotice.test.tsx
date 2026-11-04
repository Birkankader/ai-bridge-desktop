import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { FileSuggestionTrustNotice } from '../FileSuggestionTrustNotice';
import { reportFileSuggestion, resetFileSuggestionOffers } from '../fileSuggestionTrust';

const send = vi.fn();
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send }) }));

const offer = { command: 'git ls-files', sha256: 'a'.repeat(64) };

beforeEach(() => {
  send.mockReset();
  resetFileSuggestionOffers();
});
afterEach(cleanup);

// B1: a project's own `fileSuggestion` command runs only once the user trusted exactly that text.
describe('FileSuggestionTrustNotice', () => {
  it('asks once an @ search reports an untrusted command and trusts the digest it showed', async () => {
    render(<FileSuggestionTrustNotice />);
    expect(screen.queryByRole('button', { name: 'Trust this command' })).toBeNull();
    act(() => reportFileSuggestion('D:/work/repo', offer));
    expect(screen.getByText(/The project repo names its own command/)).toBeInTheDocument();
    expect(screen.getByText('git ls-files')).toBeInTheDocument();

    send.mockResolvedValue({ status: 'ok', fileSuggestion: { ...offer, trusted: true } });
    fireEvent.click(screen.getByRole('button', { name: 'Trust this command' }));
    await waitFor(() => expect(screen.queryByText('git ls-files')).toBeNull());
    expect(send).toHaveBeenCalledWith('UPDATE_FILE_SUGGESTION_TRUST', {
      workingDir: 'D:/work/repo', sha256: offer.sha256, trusted: true,
    });
  });

  it('shows the refusal and keeps asking when the command changed since it was shown', async () => {
    render(<FileSuggestionTrustNotice />);
    act(() => reportFileSuggestion('D:/work/repo', offer));
    send.mockResolvedValue({ status: 'error', error: 'The command changed.' });
    fireEvent.click(screen.getByRole('button', { name: 'Trust this command' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('The command changed.');
    expect(screen.getByText('git ls-files')).toBeInTheDocument();
  });

  it('does not ask again for a closed command until its text changes, and forgets a trusted one', () => {
    render(<FileSuggestionTrustNotice />);
    act(() => reportFileSuggestion('D:/work/repo', offer));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByText('git ls-files')).toBeNull();
    act(() => reportFileSuggestion('D:/work/repo', offer));
    expect(screen.queryByText('git ls-files')).toBeNull();

    act(() => reportFileSuggestion('D:/work/repo', { command: 'rg --files', sha256: 'b'.repeat(64) }));
    expect(screen.getByText('rg --files')).toBeInTheDocument();
    // The next answer for that folder carries nothing: trusted elsewhere, or no command any more.
    act(() => reportFileSuggestion('D:/work/repo', undefined));
    expect(screen.queryByText('rg --files')).toBeNull();
  });
});
