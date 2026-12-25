import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { nativeGroup, nativeTask } from '@/__tests__/nativeDelegationFixtures';
import type { NativeTaskGroup } from '@/shared';
import { TaskBoardButton } from '../../SessionHeader/TaskBoardButton';
import { resetBoardStateForTests, setBoardOpen, useBoardOpen } from '../boardState';

const chat = vi.hoisted(() => ({ isNative: true, group: null as NativeTaskGroup | null, runningCount: 0 }));
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => chat }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContextOrNull: () => ({ currentSessionId: 'root' }) }));

function Board() {
  return useBoardOpen() ? <p>board</p> : null;
}
const renderButton = () => render(<><TaskBoardButton /><Board /></>);
const button = () => screen.queryByRole('button', { name: 'Subtasks' });

describe('the subtasks button of the top bar', () => {
  beforeEach(() => {
    window.localStorage.clear();
    resetBoardStateForTests();
    Object.assign(chat, { isNative: true, group: null, runningCount: 0 });
  });

  it('is not there in a chat that handed no work out', () => {
    renderButton();
    expect(button()).toBeNull();
  });

  it('is there once the chat has subtasks, also after they ended, and opens the board', () => {
    chat.group = nativeGroup({ tasks: [nativeTask({ status: 'completed' })] });
    renderButton();
    expect(button()).toHaveTextContent(/^$/);
    fireEvent.click(button()!);
    expect(screen.getByText('board')).toBeInTheDocument();
    expect(button()).toHaveAttribute('aria-pressed', 'true');
  });

  it('says how many subtasks are still at work', () => {
    Object.assign(chat, { group: nativeGroup(), runningCount: 2 });
    renderButton();
    expect(button()).toHaveTextContent('2');
  });

  it('is there while the board is open without a subtask, and closes it', () => {
    renderButton();
    act(() => setBoardOpen(true, 'root'));
    fireEvent.click(button()!);
    expect(screen.queryByText('board')).toBeNull();
    expect(button()).toBeNull();
  });

  it('is never there in a chat of another agent', () => {
    Object.assign(chat, { isNative: false, group: nativeGroup() });
    renderButton();
    act(() => setBoardOpen(true, 'root'));
    expect(button()).toBeNull();
  });
});
