import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { MessageType, type SessionParent } from '@/shared';
import { i18n } from '@/i18n';
import { projectNativeEvent } from '@/hooks/chatStream/nativeProjection';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';
import { GoalStatusLine, latestGoalOf } from '../GoalStatusLine';
import { ChildChatBar } from '../ChildChatBar';
import { UserMessageRenderer } from '../message-renderers/UserMessageRenderer';

const send = vi.hoisted(() => vi.fn());
const navigateToSession = vi.hoisted(() => vi.fn());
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
});
