import { composerPanelShortcutLabel } from '@/pages/ChatPage/ChatInput/composerPanelRequest';

/** The key that opens the same file picker from anywhere in the chat. */
export function MentionShortcutHint() {
  return <span className="text-[0.8461rem] text-text-secondary whitespace-nowrap">{composerPanelShortcutLabel('mention')}</span>;
}
