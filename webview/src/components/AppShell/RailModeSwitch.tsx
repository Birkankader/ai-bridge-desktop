import { ChatBubbleLeftRightIcon, CodeBracketIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';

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

const TAB = 'flex h-[28px] min-w-0 flex-1 items-center justify-center gap-1.5 rounded-[6px] px-2 text-[1rem] focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus';

/**
 * The rail's two modes. **Chat**: a conversation with no project, in the app's own folder for
 * such chats, where the agent is told to talk and to touch files only when asked. **Code**: work
 * in a project folder, as the rail has always listed them. The mode is where the window is, not a
 * setting: switching moves the window, and each side remembers where it was.
 */
export function RailModeSwitch({ chatMode, onChat, onCode }: { chatMode: boolean; onChat: () => void; onCode: () => void }) {
  const { t } = useTranslation('shell');
  const tone = (on: boolean) => (on
    ? 'bg-surface-raised font-medium text-text-primary shadow-sm'
    : 'text-text-secondary hover:text-text-primary');
  return (
    <div role="tablist" aria-label={t('rail.mode')} data-rail-mode={chatMode ? 'chat' : 'code'} className="mb-1 flex shrink-0 gap-0.5 rounded-[8px] bg-surface-sunken p-0.5">
      <button type="button" role="tab" aria-selected={chatMode} title={t('rail.modeChatHint')} onClick={onChat} className={`${TAB} ${tone(chatMode)}`}>
        <ChatBubbleLeftRightIcon width={14} height={14} aria-hidden="true" />
        <span className="truncate">{t('rail.modeChat')}</span>
      </button>
      <button type="button" role="tab" aria-selected={!chatMode} title={t('rail.modeCodeHint')} onClick={onCode} className={`${TAB} ${tone(!chatMode)}`}>
        <CodeBracketIcon width={14} height={14} aria-hidden="true" />
        <span className="truncate">{t('rail.modeCode')}</span>
      </button>
    </div>
  );
}
