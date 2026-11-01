import { afterEach, beforeEach, describe, it, expect, vi } from 'vitest';
import { InputModeValues } from '@/types/chatInput';
import { MessageType } from '@/shared';
import { SET_COMPOSER_DRAFT_EVENT } from '@/pages/ChatPage/ChatInput/composerEvents';
import { GoalCommand } from '../goal';
import type { CommandPaletteServices } from '../../../types';

const request = vi.hoisted(() => vi.fn());
vi.mock('@/api/bridge/BridgeClient', () => ({ getBridgeClient: () => ({ request }) }));

function run(input: string, session = 'chat' as string | null) {
  const sendMessage = vi.fn();
  const command = new GoalCommand();
  command._bind(() => ({
    chatStream: { input, sendMessage },
    session: { currentSessionId: session, workingDirectory: '/project', inputMode: InputModeValues.ASK_BEFORE_EDIT },
  } as unknown as CommandPaletteServices));
  return { sendMessage, done: command.execute() };
}

describe('/goal', () => {
  const drafts: string[] = [];
  const onDraft = (event: Event) => { drafts.push((event as CustomEvent<{ text: string }>).detail.text); };
  beforeEach(() => {
    drafts.length = 0;
    request.mockReset();
    request.mockResolvedValue({ status: 'ok' });
    window.addEventListener(SET_COMPOSER_DRAFT_EVENT, onDraft);
  });
  afterEach(() => window.removeEventListener(SET_COMPOSER_DRAFT_EVENT, onDraft));

  it('sends the condition as the turn that sets the goal', async () => {
    const { sendMessage, done } = run('/goal  all tests pass ');
    await done;
    expect(sendMessage).toHaveBeenCalledWith('all tests pass', InputModeValues.ASK_BEFORE_EDIT, undefined, undefined, { goal: 'all tests pass' });
    expect(request).not.toHaveBeenCalled();
  });

  it.each([['pause', 'paused'], ['resume', 'active'], ['clear', 'cleared']])('%s changes the goal the chat has', async (word, status) => {
    const { sendMessage, done } = run(`/goal ${word}`);
    await done;
    expect(sendMessage).not.toHaveBeenCalled();
    expect(request).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_GOAL, { workingDir: '/project', sessionId: 'chat', status });
  });

  it('completes the name and never sends half a command', async () => {
    for (const input of ['/go', '/goal']) {
      const { sendMessage, done } = run(input);
      await done;
      expect(sendMessage).not.toHaveBeenCalled();
    }
    expect(drafts).toEqual(['/goal ', '/goal ']);
  });

  it('does nothing with a name and no condition', async () => {
    const { sendMessage, done } = run('/goal   ');
    await done;
    expect(sendMessage).not.toHaveBeenCalled();
    expect(request).not.toHaveBeenCalled();
  });
});
