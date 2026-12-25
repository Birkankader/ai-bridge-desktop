import { ChatBubbleLeftRightIcon, CodeBracketIcon } from '@heroicons/react/24/outline';
import { useSettingsOrNull } from '@/contexts/SettingsContext';
import { useTranslation } from '@/i18n';
import { Tabs } from '@/components/Tabs';

/**
 * Where the last code place and the folder of the chats without a project are remembered, per
 * browser profile. Conveniences only: with nothing stored the switch still works, it just lands
 * on the first environment.
 */
const CHAT_DIR_KEY = 'aibridge:rail:chatDir';
const lastCodeKey = (panelId: string) => `aibridge:rail:lastCode:${panelId}`;

function read(key: string): string | null {
  try { return window.localStorage.getItem(key); } catch { return null; }
}
function write(key: string, value: string): void {
  try { window.localStorage.setItem(key, value); } catch { /* a private window keeps nothing */ }
}

/** The folder of the chats without a project, once this profile has opened one. */
export function knownChatDir(): string | null {
  return read(CHAT_DIR_KEY);
}
/** The folder of the chats without a project, which a list of the user's projects leaves out. */
export function useChatDir(): string | null {
  return useSettingsOrNull()?.chatDir ?? knownChatDir();
}
export function rememberChatDir(path: string): void {
  if (read(CHAT_DIR_KEY) !== path) write(CHAT_DIR_KEY, path);
}
/** The chat page this window was last on in a project, as a path with its query. */
export function lastCodePlace(panelId: string): string | null {
  const place = read(lastCodeKey(panelId));
  // Only a chat page of the app comes back: never anything else a stored string could name.
  return place && /^\/sessions\/[^/?#]+\?/.test(place) ? place : null;
}
export function rememberCodePlace(panelId: string, place: string): void {
  write(lastCodeKey(panelId), place);
}

/**
 * The rail's two modes. **Chat**: a conversation with no project, in the app's own folder for
 * such chats, where the agent is told to talk and to touch files only when asked. **Code**: work
 * in a project folder, as the rail has always listed them. The mode is where the window is, not a
 * setting: switching moves the window, and each side remembers where it was. Because it moves the
 * window, an arrow key only moves the focus; Enter or Space switches.
 */
export function RailModeSwitch({ chatMode, onChat, onCode }: { chatMode: boolean; onChat: () => void; onCode: () => void }) {
  const { t } = useTranslation('shell');
  return (
    <Tabs
      look="segmented"
      fill
      activation="manual"
      label={t('rail.mode')}
      className="mb-1 shrink-0"
      data={{ 'data-rail-mode': chatMode ? 'chat' : 'code' }}
      value={chatMode ? 'chat' : 'code'}
      onSelect={(mode) => (mode === 'chat' ? onChat() : onCode())}
      items={[
        {
          id: 'chat',
          title: t('rail.modeChatHint'),
          icon: <ChatBubbleLeftRightIcon width={14} height={14} aria-hidden="true" />,
          label: <span className="truncate">{t('rail.modeChat')}</span>,
        },
        {
          id: 'code',
          title: t('rail.modeCodeHint'),
          icon: <CodeBracketIcon width={14} height={14} aria-hidden="true" />,
          label: <span className="truncate">{t('rail.modeCode')}</span>,
        },
      ]}
    />
  );
}
