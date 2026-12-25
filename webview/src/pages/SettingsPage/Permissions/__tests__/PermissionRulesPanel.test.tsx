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
    fireEvent.click(screen.getByRole('button', { name: 'Delete: cargo test' }));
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
    expect(screen.queryByRole('button', { name: /^Delete/ })).toBeNull();
    // What is in the file is not known, so it is not said to hold none.
    expect(screen.queryByText(/No command rules yet|No denied commands yet/)).toBeNull();
  });

  it('says there are none only once it knows', async () => {
    stored = [];
    render(<PermissionRulesPanel />);
    expect(screen.queryByText(/No command rules yet|No denied commands yet/)).toBeNull();
    expect(await screen.findByText(/No command rules yet/)).toBeInTheDocument();
    expect(screen.getByText(/No denied commands yet/)).toBeInTheDocument();
  });

  it('says why the rules could not be read, not that there are none', async () => {
    bridge.send.mockImplementation(async () => { throw new Error('The rules could not be read.'); });
    render(<PermissionRulesPanel />);
    expect(await screen.findByRole('alert')).toHaveTextContent('The rules could not be read.');
    expect(screen.queryByText(/No command rules yet|No denied commands yet/)).toBeNull();
  });

  describe('deny rules', () => {
    let denied: Array<{ id: string; prefix: string }>;

    beforeEach(() => {
      denied = [{ id: 'deny-1', prefix: 'rm -rf' }];
      bridge.send.mockImplementation(async (type: string, payload?: { id?: string; prefix?: string }) => {
        if (type === MessageType.GET_NATIVE_PERMISSION_RULES) return { rules: [], deny: denied };
        if (type === MessageType.DELETE_NATIVE_PERMISSION_RULE) {
          denied = denied.filter(rule => rule.id !== payload?.id);
          return { status: 'ok' };
        }
        if (type === MessageType.CREATE_NATIVE_PERMISSION_DENY_RULE) {
          if (payload?.prefix?.includes(';')) return { status: 'error', error: 'Not plain words.' };
          denied = [...denied, { id: 'deny-2', prefix: payload?.prefix ?? '' }];
          return { status: 'ok' };
        }
        throw new Error(`unexpected ${type}`);
      });
    });

    it('lists, adds and deletes a deny rule', async () => {
      render(<PermissionRulesPanel />);
      expect(await screen.findByText('rm -rf')).toBeInTheDocument();
      const input = screen.getByRole('textbox');
      fireEvent.change(input, { target: { value: '  git push ' } });
      fireEvent.submit(input);
      expect(await screen.findByText('git push')).toBeInTheDocument();
      expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_PERMISSION_DENY_RULE, { prefix: 'git push' });
      expect(input).toHaveValue('');
      fireEvent.click(screen.getByRole('button', { name: 'Delete: rm -rf' }));
      await waitFor(() => expect(screen.queryByText('rm -rf')).toBeNull());
      expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_PERMISSION_RULE, { id: 'deny-1' });
    });

    it('shows the core refusal and keeps what was typed', async () => {
      render(<PermissionRulesPanel />);
      await screen.findByText('rm -rf');
      const input = screen.getByRole('textbox');
      fireEvent.change(input, { target: { value: 'rm; x' } });
      fireEvent.submit(input);
      expect(await screen.findByRole('alert')).toHaveTextContent('Not plain words.');
      expect(input).toHaveValue('rm; x');
    });
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<PermissionRulesPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
  });
});
