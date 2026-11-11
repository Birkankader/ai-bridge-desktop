import toast from 'react-hot-toast';
import { i18n } from '@/i18n';
import { MessageType } from '@/shared';
import type { useBridge } from '@/hooks/useBridge';

export async function openChatWithoutFolder(send: ReturnType<typeof useBridge>['send'], open: (path: string) => void) {
  try {
    const { path, error } = await send<{ path?: string; error?: string }>(MessageType.OPEN_CHAT_WITHOUT_FOLDER, {});
    if (!path) throw new Error(error);
    open(path);
  } catch (error) {
    toast.error(i18n.t('common:openChatFailed') + (error instanceof Error && error.message ? ` (${error.message})` : ''));
  }
}
