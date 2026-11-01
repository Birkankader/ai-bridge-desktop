import { i18n } from '@/i18n';
import { getBridgeClient } from '@/api/bridge/BridgeClient';
import { setComposerDraft } from '@/pages/ChatPage/ChatInput/composerEvents';
import { MessageType } from '@/shared';
import { SlashCommand } from '../../types';

const NAME = '/goal';
const UPDATES: Record<string, 'paused' | 'active' | 'cleared'> = { pause: 'paused', resume: 'active', clear: 'cleared' };

/**
 * `/goal <condition>` sets the chat's goal with the turn that starts working on it, and
 * `/goal pause|resume|clear` changes the goal it has. The name alone completes the composer, so a
 * half-written command is never sent.
 */
export class GoalCommand extends SlashCommand {
  readonly id = 'goal-command';
  readonly label = NAME;
  readonly order = -1;

  get description(): string {
    return i18n.t('commandPalette:goal.description');
  }

  async execute(): Promise<void> {
    const services = this.getServices();
    const input = services.chatStream.input;
    const rest = input.startsWith(NAME) ? input.slice(NAME.length) : '';
    if (!/^\s/.test(rest)) {
      setComposerDraft(`${NAME} `);
      return;
    }
    const text = rest.trim();
    if (!text) return;
    const update = UPDATES[text.toLowerCase()];
    if (update) {
      const { currentSessionId, workingDirectory } = services.session;
      if (!currentSessionId || !workingDirectory) return;
      await getBridgeClient().request(MessageType.UPDATE_NATIVE_GOAL, {
        workingDir: workingDirectory, sessionId: currentSessionId, status: update,
      });
      return;
    }
    services.chatStream.sendMessage(text, services.session.inputMode, undefined, undefined, { goal: text });
  }
}
