import { SlashCommand } from '../../types';
import { i18n } from '@/i18n';
import { shortcutMatches } from '@/shortcuts/registry';
import { clearConversation } from '../../clearConversation';

export class ClearCommand extends SlashCommand {
  readonly id = 'cmd-clear';
  readonly label = '/clear';

  get description(): string {
    return i18n.t('commandPalette:slashCommands.clearDescription');
  }

  async execute(): Promise<void> {
    await clearConversation(this.getServices());
  }

  bindKeyboard(e: KeyboardEvent): boolean {
    return shortcutMatches('clear-conversation', e);
  }
}
