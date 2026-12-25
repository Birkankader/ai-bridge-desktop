import { describe, it, expect, vi } from 'vitest';
import { clearConfirmMessage, clearConversation, runningWorkOf } from '../clearConversation';
import type { CommandPaletteServices, RunningWork } from '../types';
import type { RuntimeTask } from '@/shared';

const IDLE: RunningWork = { busy: false, replying: false, queued: 0, children: 0, goal: false };

/** Services whose `runningWork` is read from `work` each time, as the provider's getter is. */
function makeServices(work: { current: RunningWork }, confirm: (options: unknown) => Promise<boolean> = () => Promise.resolve(true)) {
  const calls: string[] = [];
  const services = {
    chatStream: {
      get runningWork() { return work.current; },
      stop: vi.fn(() => calls.push('stop')),
      pauseGoal: vi.fn(() => calls.push('pauseGoal')),
      resetForSessionSwitch: vi.fn(() => calls.push('resetForSessionSwitch')),
    },
    session: { resetToNewSession: vi.fn(() => calls.push('resetToNewSession')) },
    ui: { confirm: vi.fn(confirm) },
  } as unknown as CommandPaletteServices;
  return { services, calls };
}

describe('clearConversation', () => {
  it('starts a new chat at once when nothing is running', async () => {
    const { services, calls } = makeServices({ current: IDLE });
    await clearConversation(services);
    expect(services.ui.confirm).not.toHaveBeenCalled();
    expect(calls).toEqual(['resetForSessionSwitch', 'resetToNewSession']);
  });

  it.each<[string, Partial<RunningWork>]>([
    ['a reply in progress', { busy: true, replying: true }],
    ['a queued message', { busy: true, queued: 1 }],
    ['a running child task', { children: 2 }],
    ['an active goal', { goal: true }],
  ])('asks first when the chat has %s', async (_name, running) => {
    const { services } = makeServices({ current: { ...IDLE, ...running } });
    await clearConversation(services);
    expect(services.ui.confirm).toHaveBeenCalledTimes(1);
    expect(vi.mocked(services.ui.confirm).mock.calls[0][0]).toMatchObject({
      title: 'Stop and start a new chat?',
      confirmLabel: 'Stop and start a new chat',
      variant: 'danger',
    });
  });

  it('changes nothing when the question is declined', async () => {
    const { services, calls } = makeServices({ current: { ...IDLE, busy: true, replying: true, goal: true } }, () => Promise.resolve(false));
    await clearConversation(services);
    expect(calls).toEqual([]);
  });

  it('pauses the goal and stops the chat before it starts a new one', async () => {
    const { services, calls } = makeServices({ current: { busy: true, replying: true, queued: 1, children: 1, goal: true } });
    await clearConversation(services);
    expect(calls).toEqual(['pauseGoal', 'stop', 'resetForSessionSwitch', 'resetToNewSession']);
  });

  it('does not stop a turn that ended while the question was open', async () => {
    const work = { current: { ...IDLE, busy: true, replying: true } };
    const { services, calls } = makeServices(work, async () => {
      work.current = IDLE;
      return true;
    });
    await clearConversation(services);
    expect(calls).toEqual(['resetForSessionSwitch', 'resetToNewSession']);
  });

  it('ignores a second request while the first one is asking', async () => {
    let answer: (value: boolean) => void = () => {};
    const { services, calls } = makeServices({ current: { ...IDLE, busy: true, replying: true } },
      () => new Promise<boolean>((resolve) => { answer = resolve; }));
    const first = clearConversation(services);
    await clearConversation(services);
    expect(services.ui.confirm).toHaveBeenCalledTimes(1);
    expect(calls).toEqual([]);
    answer(true);
    await first;
    expect(calls).toEqual(['stop', 'resetForSessionSwitch', 'resetToNewSession']);
    // Once answered, the next request asks again.
    const third = clearConversation(services);
    expect(services.ui.confirm).toHaveBeenCalledTimes(2);
    answer(false);
    await third;
  });
});

describe('clearConfirmMessage', () => {
  it('names only what applies, between the lead and what stays', () => {
    expect(clearConfirmMessage({ ...IDLE, busy: true, replying: true }))
      .toBe('This chat is still working. The reply in progress is stopped. The chat stays in the sidebar.');
    expect(clearConfirmMessage({ ...IDLE, busy: true, queued: 1, children: 3 }))
      .toBe('This chat is still working. 3 subtasks are cancelled. 1 queued message is not sent. The chat stays in the sidebar.');
    expect(clearConfirmMessage({ ...IDLE, goal: true }))
      .toBe('This chat is still working. Its goal is paused. The chat stays in the sidebar.');
  });
});

describe('runningWorkOf', () => {
  const task = (state: RuntimeTask['state'], extra: Partial<RuntimeTask> = {}): RuntimeTask =>
    ({ id: state, sessionId: 's', workingDir: '/p', state, createdAt: 0, userMessageId: `m-${state}`, ...extra });

  it('counts the queue as the queue bar does, without child tasks', () => {
    const work = runningWorkOf({
      isStreaming: false,
      isBusy: true,
      runtimeTask: task('queued'),
      pendingTasks: [task('queued'), task('queued', { id: 'child', native: { nativeTaskId: 'c1' } as RuntimeTask['native'] })],
      messages: [],
    }, 0);
    expect(work).toEqual({ busy: true, replying: false, queued: 1, children: 0, goal: false });
  });

  it('sees a reply in a task that left the queue, and a goal that would go on', () => {
    const work = runningWorkOf({
      isStreaming: false,
      isBusy: true,
      runtimeTask: task('running'),
      pendingTasks: [],
      messages: [{ nativeGoal: { goalId: 'g', objective: 'ship', status: 'waiting', turnsUsed: 2 } }],
    }, 1);
    expect(work).toEqual({ busy: true, replying: true, queued: 0, children: 1, goal: true });
  });

  it('does not count a paused goal', () => {
    const work = runningWorkOf({
      isStreaming: false, isBusy: false, runtimeTask: null, pendingTasks: [],
      messages: [{ nativeGoal: { goalId: 'g', objective: 'ship', status: 'paused', turnsUsed: 2 } }],
    }, 0);
    expect(work.goal).toBe(false);
  });
});
