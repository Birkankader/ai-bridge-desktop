import { useTranslation } from '@/i18n';
import { composerPanelShortcutLabel } from './composerPanelRequest';

/**
 * The composer's own words: the collapsed bar, the minimize button and the
 * commands button. They live in the `chat` catalog like the rest of the
 * composer, so every language carries them, and the commands hint names the key
 * that opens the panel from anywhere in the chat.
 */
export function useComposerLabels() {
  const { t } = useTranslation('chat');
  return {
    open: t('chatInput.composer.open'),
    collapse: t('chatInput.composer.collapse'),
    commands: t('chatInput.composer.commands'),
    commandsHint: t('chatInput.composer.commandsHint', { shortcut: composerPanelShortcutLabel('slash') }),
    draft: t('chatInput.composer.draft'),
  };
}
