import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MessageType } from '@/shared';
const { send } = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send }) }));
import { UserEnvironment } from '..';

const values = { ANTHROPIC_AUTH_TOKEN: 'fixture-secret', ANTHROPIC_BASE_URL: 'https://office.example', ANTHROPIC_MODEL: 'office-model' };
beforeEach(() => {
  send.mockReset();
  send.mockImplementation(async type => type === MessageType.GET_WINDOWS_USER_ENV ? { status: 'ok', supported: true, values } : { status: 'ok', code: 'connected', httpStatus: 200 });
});
async function open() {
  render(<UserEnvironment />);
  await waitFor(() => expect(screen.getByLabelText('ANTHROPIC_AUTH_TOKEN')).toHaveValue('fixture-secret'));
}
describe('User Env settings', () => {
  it('loads existing values, masks only the token, and toggles its eye accessibly', async () => {
    await open();
    const token = screen.getByLabelText('ANTHROPIC_AUTH_TOKEN');
    expect(token).toHaveAttribute('type', 'password');
    expect(screen.getByLabelText('ANTHROPIC_BASE_URL')).toHaveAttribute('type', 'text');
    fireEvent.click(screen.getByRole('button', { name: 'Show token' }));
    expect(token).toHaveAttribute('type', 'text');
    expect(screen.getByRole('button', { name: 'Hide token' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Hide token' }));
    expect(token).toHaveAttribute('type', 'password');
    expect(send).toHaveBeenCalledTimes(1);
  });
  it('saves only a changed field on blur and can clear it', async () => {
    await open();
    const model = screen.getByLabelText('ANTHROPIC_MODEL');
    fireEvent.blur(model);
    expect(send).toHaveBeenCalledTimes(1);
    fireEvent.change(model, { target: { value: 'new-model' } });
    expect(send).toHaveBeenCalledTimes(1);
    fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SAVE_WINDOWS_USER_ENV, { key: 'ANTHROPIC_MODEL', value: 'new-model' }));
    fireEvent.change(model, { target: { value: '' } }); fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SAVE_WINDOWS_USER_ENV, { key: 'ANTHROPIC_MODEL', value: '' }));
  });
  it('tests current typed values without requiring a save or reporting stale success after an edit', async () => {
    let finish!: (value: unknown) => void;
    await open();
    send.mockImplementation(type => type === MessageType.TEST_CONNECTION ? new Promise(resolve => { finish = resolve; }) : Promise.resolve({ status: 'ok' }));
    fireEvent.change(screen.getByLabelText('ANTHROPIC_BASE_URL'), { target: { value: 'https://new.example' } });
    fireEvent.click(screen.getByRole('button', { name: 'Test Connection' }));
    expect(send).toHaveBeenLastCalledWith(MessageType.TEST_CONNECTION, { values: { ...values, ANTHROPIC_BASE_URL: 'https://new.example' } }, { timeout: 20_000 });
    fireEvent.change(screen.getByLabelText('ANTHROPIC_MODEL'), { target: { value: 'changed' } });
    await act(async () => { finish({ status: 'ok', code: 'connected' }); });
    expect(screen.queryByText(/The API accepted/)).not.toBeInTheDocument();
  });
  it('shows successful API evidence and clears it as soon as fields change', async () => {
    await open();
    fireEvent.click(screen.getByRole('button', { name: 'Test Connection' }));
    expect(await screen.findByText(/The API accepted this token and model/)).toHaveTextContent('HTTP 200');
    fireEvent.change(screen.getByLabelText('ANTHROPIC_AUTH_TOKEN'), { target: { value: 'changed' } });
    expect(screen.queryByText(/The API accepted/)).not.toBeInTheDocument();
  });
  it('keeps a failed token save visible after a different field saves successfully, then retries', async () => {
    await open();
    send.mockImplementation(async (_type, payload) => ({ status: payload.key === 'ANTHROPIC_AUTH_TOKEN' ? 'error' : 'ok' }));
    const token = screen.getByLabelText('ANTHROPIC_AUTH_TOKEN');
    fireEvent.change(token, { target: { value: 'changed' } }); fireEvent.blur(token);
    const model = screen.getByLabelText('ANTHROPIC_MODEL');
    fireEvent.change(model, { target: { value: 'new' } }); fireEvent.blur(model);
    expect(await screen.findByText(/Could not save/)).toBeInTheDocument();
    await waitFor(() => expect(send).toHaveBeenCalledWith(MessageType.SAVE_WINDOWS_USER_ENV, { key: 'ANTHROPIC_MODEL', value: 'new' }));
    expect(screen.getByText(/Could not save/)).toBeInTheDocument();
    send.mockResolvedValue({ status: 'ok' });
    fireEvent.blur(token);
    expect(await screen.findByText(/Saved to User Env/)).toBeInTheDocument();
  });
  it.each([{ status: 'ok', supported: false }, { status: 'error' }])('does not allow edits when the user environment is unavailable (%#)', async response => {
    send.mockResolvedValue(response);
    render(<UserEnvironment />);
    await waitFor(() => expect(screen.queryByText(/Reading User Env/)).not.toBeInTheDocument());
    expect(screen.getByLabelText('ANTHROPIC_AUTH_TOKEN')).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Test Connection' })).toBeDisabled();
  });
  it('re-saves the original value after an uncertain failed write, allowing the user to undo the edit', async () => {
    await open();
    send.mockResolvedValue({ status: 'error' });
    const model = screen.getByLabelText('ANTHROPIC_MODEL');
    fireEvent.change(model, { target: { value: 'new' } }); fireEvent.blur(model);
    await screen.findByText(/Could not save/);
    send.mockResolvedValue({ status: 'ok' });
    fireEvent.change(model, { target: { value: 'office-model' } }); fireEvent.blur(model);
    await waitFor(() => expect(send).toHaveBeenLastCalledWith(MessageType.SAVE_WINDOWS_USER_ENV, { key: 'ANTHROPIC_MODEL', value: 'office-model' }));
    expect(await screen.findByText(/Saved to User Env/)).toBeInTheDocument();
  });
});
