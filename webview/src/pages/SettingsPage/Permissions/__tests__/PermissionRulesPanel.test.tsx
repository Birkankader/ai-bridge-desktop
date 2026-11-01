import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { PermissionRulesPanel } from '../PermissionRulesPanel';

const activeRule = {
  id: 'rule-1',
  prefix: 'cargo test',
  shell: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe',
  roots: ['C:\\work\\project'],
  active: true,
  reason: null,
};

const inactiveRule = {
  id: 'rule-2',
  prefix: 'python',
  shell: 'C:\\Windows\\System32\\cmd.exe',
  roots: ['C:\\work\\project'],
  active: false,
  reason: '`python` is a shell, interpreter or launcher.',
};

let stored: Array<typeof activeRule | typeof inactiveRule>;

beforeEach(() => {
  stored = [activeRule, inactiveRule];
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload?: { id?: string }) => {
    if (type === MessageType.GET_NATIVE_PERMISSION_RULES) return { rules: stored };
    if (type === MessageType.DELETE_NATIVE_PERMISSION_RULE) {
      stored = stored.filter(rule => rule.id !== payload?.id);
      return { status: 'ok' };
    }
    throw new Error(`unexpected ${type}`);
  });
});

describe('PermissionRulesPanel', () => {
  it('lists active and inactive rules and deletes exactly one', async () => {
    render(<PermissionRulesPanel />);
    expect(await screen.findByText('cargo test')).toBeInTheDocument();
    // A saved open-launcher rule stays listed, marked inactive, with the core's reason.
    expect(screen.getByText('Inactive')).toBeInTheDocument();
    expect(screen.getByText(/shell, interpreter or launcher/)).toBeInTheDocument();
    expect(screen.getAllByText(/Project: project/)).toHaveLength(2);
    fireEvent.click(screen.getAllByRole('button', { name: 'Delete' })[0]);
    await waitFor(() => expect(screen.queryByText('cargo test')).toBeNull());
    expect(screen.getByText('python')).toBeInTheDocument();
    expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PERMISSION_RULE, { id: 'rule-1' });
  });

  it('shows the notice instead of rules when the file cannot be read', async () => {
    bridge.send.mockImplementation(async () => ({
      rules: [],
      notice: 'native-permission-rules.json is unusable (a rule is malformed); no command rules apply',
    }));
    render(<PermissionRulesPanel />);
    expect(await screen.findByRole('status')).toHaveTextContent('unusable');
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<PermissionRulesPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
  });
});
