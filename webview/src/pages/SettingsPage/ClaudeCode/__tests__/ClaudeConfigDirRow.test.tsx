import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';

const sendMock = vi.fn();
const toastError = vi.hoisted(() => vi.fn());
vi.mock('react-hot-toast', () => ({ default: { error: toastError } }));
let mockScope: 'global' | 'project' = 'global';
let mockWorkingDir: string | null = '/proj';

vi.mock('@/hooks/useBridge', () => ({
  useBridge: () => ({ send: sendMock }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ scope: mockScope }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: mockWorkingDir }),
}));

import { ClaudeConfigDirRow } from '../ClaudeConfigDirRow';
import { MessageType } from '@/shared';

interface Info {
  effective: string;
  globalSetting: string | null;
  projectSetting: string | null;
  inherited: string | null;
}

function mockInfo(info: Info) {
  sendMock.mockImplementation((type: string) => {
    if (type === MessageType.GET_CLAUDE_CONFIG_DIR) return Promise.resolve(info);
    return Promise.resolve({ status: 'ok' });
  });
}

beforeEach(() => {
  sendMock.mockReset();
  toastError.mockReset();
  mockScope = 'global';
  mockWorkingDir = '/proj';
});

describe('ClaudeConfigDirRow', () => {
  it('labels the field with the variable name verbatim', async () => {
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    expect(await screen.findByText('CLAUDE_CONFIG_DIR')).toBeInTheDocument();
  });

  it('shows the active directory', async () => {
    mockInfo({ effective: '/home/u/.claude-work', globalSetting: '/home/u/.claude-work', projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    expect(await screen.findByText(/Active: \/home\/u\/\.claude-work/)).toBeInTheDocument();
  });

  it('has no Save button (saves on blur)', async () => {
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);
    expect(screen.queryByRole('button', { name: /save/i })).not.toBeInTheDocument();
  });

  it('saves the edited value to the active scope on blur', async () => {
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '/new/.claude-work' } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(sendMock).toHaveBeenCalledWith(MessageType.SAVE_CLAUDE_CONFIG_DIR, {
        value: '/new/.claude-work',
        scope: 'global',
        workingDir: '/proj',
      });
    });
  });

  it('does not save on blur when the value is unchanged', async () => {
    mockInfo({ effective: '/g', globalSetting: '/g', projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR') as HTMLInputElement;
    fireEvent.blur(input);

    expect(sendMock).not.toHaveBeenCalledWith(MessageType.SAVE_CLAUDE_CONFIG_DIR, expect.anything());
  });

  it('clearing the field saves null (back to default)', async () => {
    mockInfo({ effective: '/g', globalSetting: '/g', projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(sendMock).toHaveBeenCalledWith(MessageType.SAVE_CLAUDE_CONFIG_DIR, {
        value: null,
        scope: 'global',
        workingDir: '/proj',
      });
    });
  });

  it('disables editing for project scope when no project is open', async () => {
    mockScope = 'project';
    mockWorkingDir = null;
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Open a project/i);
    expect(screen.getByLabelText('CLAUDE_CONFIG_DIR')).toBeDisabled();
  });

  it('hides the active line but keeps the field usable when loading the directory fails', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    sendMock.mockRejectedValue(new Error('Bridge disconnected'));
    render(<ClaudeConfigDirRow />);

    await waitFor(() => expect(logged).toHaveBeenCalledWith('[ClaudeConfigDirRow] load failed', expect.any(Error)));
    expect(screen.queryByText(/Active:/)).not.toBeInTheDocument();
    expect(screen.getByLabelText('CLAUDE_CONFIG_DIR')).toBeEnabled();
    logged.mockRestore();
  });

  it('says so when the value could not be saved', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    sendMock.mockImplementation((type: string) => {
      if (type === MessageType.GET_CLAUDE_CONFIG_DIR) {
        return Promise.resolve({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
      }
      return Promise.reject(new Error('Bridge disconnected'));
    });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '/new/.claude-work' } });
    fireEvent.blur(input);

    await waitFor(() =>
      expect(toastError).toHaveBeenCalledWith('Could not save CLAUDE_CONFIG_DIR. Reopen Settings to check the value.'),
    );
    expect(logged).toHaveBeenCalledWith('[ClaudeConfigDirRow] save failed', expect.any(Error));
    logged.mockRestore();
  });
});

describe('ClaudeConfigDirRow - loading and reloading', () => {
  it('loads the directory for the active working directory and scope', async () => {
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_CLAUDE_CONFIG_DIR, { workingDir: '/proj', scope: 'global' });
  });

  it('loads without a working directory when no project is open', async () => {
    mockWorkingDir = null;
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    expect(sendMock).toHaveBeenCalledWith(MessageType.GET_CLAUDE_CONFIG_DIR, { workingDir: undefined, scope: 'global' });
  });

  it('fills the field from the stored value of the active scope', async () => {
    mockInfo({ effective: '/p', globalSetting: '/g', projectSetting: '/p', inherited: '/g' });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);
    expect(screen.getByLabelText('CLAUDE_CONFIG_DIR')).toHaveValue('/g');
  });

  it('shows the project value, not the global one, on the project scope tab', async () => {
    mockScope = 'project';
    mockInfo({ effective: '/p', globalSetting: '/g', projectSetting: '/p', inherited: '/g' });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    expect(screen.getByLabelText('CLAUDE_CONFIG_DIR')).toHaveValue('/p');
  });

  it('saves to the project scope, with the project directory, when that tab is active', async () => {
    mockScope = 'project';
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR');
    fireEvent.change(input, { target: { value: '/work/.claude' } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(sendMock).toHaveBeenCalledWith(MessageType.SAVE_CLAUDE_CONFIG_DIR, {
        value: '/work/.claude',
        scope: 'project',
        workingDir: '/proj',
      });
    });
  });

  it('trims the typed value before saving it', async () => {
    mockInfo({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR');
    fireEvent.change(input, { target: { value: '   /work/.claude  ' } });
    fireEvent.blur(input);

    await waitFor(() => {
      expect(sendMock).toHaveBeenCalledWith(
        MessageType.SAVE_CLAUDE_CONFIG_DIR,
        expect.objectContaining({ value: '/work/.claude' }),
      );
    });
  });

  it('sends nothing when the draft only differs from the stored value by whitespace', async () => {
    mockInfo({ effective: '/g', globalSetting: '/g', projectSetting: null, inherited: null });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR');
    fireEvent.change(input, { target: { value: '  /g ' } });
    fireEvent.blur(input);

    expect(sendMock).toHaveBeenCalledTimes(1); // the initial load only
  });

  it('reloads after a successful save, so the active line and the field show what was stored', async () => {
    let stored: string | null = null;
    sendMock.mockImplementation((type: string, payload: { value?: string | null }) => {
      if (type === MessageType.SAVE_CLAUDE_CONFIG_DIR) {
        stored = payload.value ?? null;
        return Promise.resolve({ status: 'ok' });
      }
      return Promise.resolve({ effective: stored ?? '/home/u/.claude', globalSetting: stored, projectSetting: null, inherited: null });
    });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active: \/home\/u\/\.claude/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR');
    fireEvent.change(input, { target: { value: '/work/.claude' } });
    fireEvent.blur(input);

    expect(await screen.findByText(/Active: \/work\/\.claude/)).toBeInTheDocument();
    expect(sendMock.mock.calls.map(([type]) => type)).toEqual([
      MessageType.GET_CLAUDE_CONFIG_DIR,
      MessageType.SAVE_CLAUDE_CONFIG_DIR,
      MessageType.GET_CLAUDE_CONFIG_DIR,
    ]);
    expect(input).toHaveValue('/work/.claude');
  });

  it('does not reload after a failed save, and leaves the typed value for another try', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    sendMock.mockImplementation((type: string) => {
      if (type === MessageType.GET_CLAUDE_CONFIG_DIR) {
        return Promise.resolve({ effective: '/home/u/.claude', globalSetting: null, projectSetting: null, inherited: null });
      }
      return Promise.reject(new Error('Bridge disconnected'));
    });
    render(<ClaudeConfigDirRow />);
    await screen.findByText(/Active:/);

    const input = screen.getByLabelText('CLAUDE_CONFIG_DIR');
    fireEvent.change(input, { target: { value: '/work/.claude' } });
    fireEvent.blur(input);

    await waitFor(() => expect(toastError).toHaveBeenCalledOnce());
    expect(sendMock.mock.calls.filter(([type]) => type === MessageType.GET_CLAUDE_CONFIG_DIR)).toHaveLength(1);
    expect(input).toHaveValue('/work/.claude');
    logged.mockRestore();
  });
});
