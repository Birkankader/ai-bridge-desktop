import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, act, waitFor } from '@testing-library/react';
import { MessageType, type SessionParent } from '@/shared';
import { i18n } from '@/i18n';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { GoalStatusLine, latestGoalOf } from '../GoalStatusLine';
import { ChildChatBar } from '../ChildChatBar';
import { UserMessageRenderer } from '../message-renderers/UserMessageRenderer';

const send = vi.hoisted(() => vi.fn());
const navigateToSession = vi.hoisted(() => vi.fn());
const pushes = vi.hoisted(() => ({ handlers: new Set<(message: { payload: unknown }) => void>() }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    subscribe: (_type: string, handler: (message: { payload: unknown }) => void) => {
      pushes.handlers.add(handler);
      return () => { pushes.handlers.delete(handler); };
    },
  }),
}));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send, isConnected: true }) }));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: 'chat', workingDirectory: '/project', navigateToSession }),
}));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: null }) }));

const frame = (seq: number, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'chat', runId: 'run', seq,
  timestamp: '2026-11-01T00:00:00.000Z', event,
});

const goalSet: EngineEvent = { type: 'goal_set', goalId: 'g1', objective: 'All tests pass', status: 'active', turnsUsed: 0 };

beforeEach(() => {
  send.mockReset();
  send.mockResolvedValue({ status: 'ok' });
  pushes.handlers.clear();
  navigateToSession.mockReset();
});

describe('the goal in the transcript', () => {
  it('folds its events into one row that keeps the condition', () => {
    let messages = projectNativeEvent([], frame(1, goalSet));
    messages = projectNativeEvent(messages, frame(2, { type: 'goal_updated', goalId: 'g1', status: 'active', turnsUsed: 2 }));
    messages = projectNativeEvent(messages, frame(3, { type: 'goal_updated', goalId: 'g1', status: 'paused', turnsUsed: 2, reason: 'Needs a key' }));
    expect(messages.filter(message => message.nativeGoal)).toHaveLength(1);
    expect(latestGoalOf(messages)).toEqual({
      goalId: 'g1', objective: 'All tests pass', status: 'paused', turnsUsed: 2, reason: 'Needs a key',
    });
  });

  it('ignores an update of a goal it never saw', () => {
    const messages = projectNativeEvent([], frame(1, { type: 'goal_updated', goalId: 'other', status: 'paused' }));
    expect(latestGoalOf(messages)).toBeUndefined();
  });

  it('draws a turn the goal started as a notice and not as the user speaking', () => {
    const messages = projectNativeEvent([], frame(1, { type: 'turn_started', messageId: 'm1', content: 'Keep going', origin: 'goal' }));
    render(<UserMessageRenderer message={messages.find(message => message.nativeOrigin === 'goal')!} />);
    expect(document.querySelector('[data-goal-turn]')).not.toBeNull();
    expect(screen.getByText(i18n.t('goal.nextTurn', { ns: 'chat' }))).toBeTruthy();
  });
});

describe('GoalStatusLine', () => {
  const goal = { goalId: 'g1', objective: 'All tests pass', status: 'active', turnsUsed: 3 };

  it('shows the condition and pauses it', () => {
    render(<GoalStatusLine goal={goal} />);
    expect(screen.getByText('All tests pass')).toBeTruthy();
    expect(screen.getByText(i18n.t('goal.turns', { ns: 'chat', used: 3 }))).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: i18n.t('goal.pause', { ns: 'chat' }) }));
    expect(send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status: 'paused' });
  });

  it('offers resume on a paused goal, with the reason, and clears it', () => {
    render(<GoalStatusLine goal={{ ...goal, status: 'paused', reason: 'Needs a key' }} />);
    expect(screen.getByText('Needs a key')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: i18n.t('goal.resume', { ns: 'chat' }) }));
    expect(send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status: 'active' });
    fireEvent.click(screen.getByRole('button', { name: i18n.t('goal.clear', { ns: 'chat' }) }));
    expect(send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status: 'cleared' });
  });

  it('offers both pause and resume while a goal waits for its provider', () => {
    render(<GoalStatusLine goal={{ ...goal, status: 'waiting', reason: 'Provider returned HTTP 503.' }} />);
    expect(screen.getByText(i18n.t('goal.status.waiting', { ns: 'chat' }))).toBeTruthy();
    expect(screen.getByText('Provider returned HTTP 503.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: i18n.t('goal.pause', { ns: 'chat' }) }));
    expect(send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status: 'paused' });
    fireEvent.click(screen.getByRole('button', { name: i18n.t('goal.resume', { ns: 'chat' }) }));
    expect(send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status: 'active' });
  });

  it.each(['achieved', 'cleared'])('leaves no line for a goal that is %s', (status) => {
    const { container } = render(<GoalStatusLine goal={{ ...goal, status }} />);
    expect(container.innerHTML).toBe('');
  });
});

describe('ChildChatBar', () => {
  const parent: SessionParent = {
    rootSessionId: 'root', rootRunId: 'run', taskId: 'task', childSessionId: 'chat', childRunId: 'child-run', title: 'Develop', status: 'running',
  };

  it('goes back to the parent', () => {
    render(<ChildChatBar parent={parent} active={false} />);
    expect(screen.queryByRole('button', { name: i18n.t('childChat.stop', { ns: 'chat' }) })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: i18n.t('childChat.backToParent', { ns: 'chat' }) }));
    expect(navigateToSession).toHaveBeenCalledWith('root', '/project');
  });

  it('stops the task of the child that is running', () => {
    render(<ChildChatBar parent={parent} active />);
    fireEvent.click(screen.getByRole('button', { name: i18n.t('childChat.stop', { ns: 'chat' }) }));
    expect(send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_TASK, {
      workingDir: '/project', rootSessionId: 'root', rootRunId: 'run', taskId: 'task',
    });
  });

  describe('the message box of a running task', () => {
    const placeholder = () => i18n.t('childChat.steerPlaceholder', { ns: 'chat' });
    const scope = { workingDir: '/project', rootSessionId: 'root', rootRunId: 'run', taskId: 'task', childSessionId: 'chat' };
    const push = (payload: Record<string, unknown>) => act(() => { pushes.handlers.forEach(handler => handler({ payload })); });
    const waiting = { messageId: 'm1', content: 'use the other file', createdAt: '2026-11-05T00:00:00.000Z' };

    it('sends what is written with Enter and keeps a new line for Shift+Enter', async () => {
      send.mockResolvedValue({ message: waiting, waiting: [waiting] });
      render(<ChildChatBar parent={parent} active />);
      const box = screen.getByRole('textbox', { name: placeholder() }) as HTMLTextAreaElement;
      fireEvent.change(box, { target: { value: 'use the other file' } });
      fireEvent.keyDown(box, { key: 'Enter', shiftKey: true });
      expect(send).not.toHaveBeenCalled();
      fireEvent.keyDown(box, { key: 'Enter' });
      expect(send).toHaveBeenCalledWith(MessageType.STEER_NATIVE_TASK, { ...scope, content: 'use the other file' });
      await waitFor(() => expect(box.value).toBe(''));
      expect(screen.getByText('use the other file')).toBeTruthy();
      expect(screen.getByText(i18n.t('childChat.steerWaiting', { ns: 'chat' }), { selector: 'p' })).toBeTruthy();
    });

    it('does not send an empty message and does not send while an IME composes', () => {
      render(<ChildChatBar parent={parent} active />);
      const box = screen.getByRole('textbox', { name: placeholder() });
      const sendButton = screen.getByRole('button', { name: i18n.t('childChat.steerSend', { ns: 'chat' }) }) as HTMLButtonElement;
      expect(sendButton.disabled).toBe(true);
      fireEvent.change(box, { target: { value: 'hello' } });
      fireEvent.keyDown(box, { key: 'Enter', keyCode: 229 });
      expect(send).not.toHaveBeenCalled();
    });

    it('keeps the text and shows the refusal when the core refuses', async () => {
      send.mockRejectedValue(new Error('This task is no longer running.'));
      render(<ChildChatBar parent={parent} active />);
      const box = screen.getByRole('textbox', { name: placeholder() }) as HTMLTextAreaElement;
      fireEvent.change(box, { target: { value: 'too late' } });
      fireEvent.click(screen.getByRole('button', { name: i18n.t('childChat.steerSend', { ns: 'chat' }) }));
      expect((await screen.findByRole('alert')).textContent).toBe('This task is no longer running.');
      expect(box.value).toBe('too late');
    });

    it('has no box when the task is not running and points to the parent chat', () => {
      render(<ChildChatBar parent={parent} active={false} />);
      expect(screen.queryByRole('textbox')).toBeNull();
      expect(screen.getByText(i18n.t('childChat.followUpHint', { ns: 'chat' }))).toBeTruthy();
    });

    it('shows the waiting messages of its own chat only, and withdraws one back into the box', async () => {
      render(<ChildChatBar parent={parent} active />);
      push({ sessionId: 'other', taskId: 'task', waiting: [{ ...waiting, content: 'not mine' }], returned: [] });
      expect(screen.queryByText('not mine')).toBeNull();
      push({ sessionId: 'chat', taskId: 'task', waiting: [waiting], returned: [] });
      expect(screen.getByText('use the other file')).toBeTruthy();
      send.mockResolvedValue({ message: waiting, waiting: [] });
      fireEvent.click(screen.getByRole('button', { name: i18n.t('childChat.steerWithdraw', { ns: 'chat' }) }));
      expect(send).toHaveBeenCalledWith(MessageType.CANCEL_NATIVE_TASK_STEER, { ...scope, messageId: 'm1' });
      await waitFor(() => expect((screen.getByRole('textbox', { name: placeholder() }) as HTMLTextAreaElement).value).toBe('use the other file'));
      expect(screen.queryByRole('button', { name: i18n.t('childChat.steerWithdraw', { ns: 'chat' }) })).toBeNull();
    });

    it('puts a message the task never read back into the box, after what is already there', () => {
      const { rerender } = render(<ChildChatBar parent={parent} active />);
      const box = () => screen.getByRole('textbox', { name: placeholder() }) as HTMLTextAreaElement;
      fireEvent.change(box(), { target: { value: 'draft' } });
      push({ sessionId: 'chat', taskId: 'task', waiting: [], returned: [waiting] });
      expect(box().value).toBe('draft\n\nuse the other file');
      expect(screen.getByRole('status').textContent).toBe(i18n.t('childChat.steerReturned', { ns: 'chat' }));
      // The task is over, but the text it never read is still there to copy.
      rerender(<ChildChatBar parent={parent} active={false} />);
      expect(box().value).toBe('draft\n\nuse the other file');
      expect((screen.getByRole('button', { name: i18n.t('childChat.steerSend', { ns: 'chat' }) }) as HTMLButtonElement).disabled).toBe(true);
      // Nothing will read it now: no promise that it will, and the box can only be copied from.
      expect(screen.queryByText(i18n.t('childChat.steerHint', { ns: 'chat' }))).toBeNull();
      expect(box().readOnly).toBe(true);
    });

    it('is there for a read-only child too', () => {
      render(<ChildChatBar parent={{ ...parent, readOnly: true }} active />);
      expect(screen.getByRole('textbox', { name: placeholder() })).toBeTruthy();
    });

    it('says once that messages wait, and shows the whole text of each as a tooltip', () => {
      render(<ChildChatBar parent={parent} active />);
      push({ sessionId: 'chat', taskId: 'task', waiting: [waiting, { ...waiting, messageId: 'm2', content: 'and the tests' }] });
      expect(screen.getAllByText(i18n.t('childChat.steerWaiting', { ns: 'chat' }))).toHaveLength(1);
      expect(screen.getByText('use the other file').getAttribute('title')).toBe('use the other file');
    });
  });
});
