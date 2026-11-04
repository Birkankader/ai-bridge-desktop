import { useEffect } from 'react';
import toast from 'react-hot-toast';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

interface TransferAnswer {
  status?: 'ok' | 'cancelled' | 'error';
  error?: string;
}

const EXPORT_EVENT = 'export-native-chat';
const IMPORT_EVENT = 'import-native-chat';

/** The ⋮ menu asks; the chat page answers (useNativeChatTransfer). */
export function requestNativeChatExport(): void {
  window.dispatchEvent(new Event(EXPORT_EVENT));
}
export function requestNativeChatImport(): void {
  window.dispatchEvent(new Event(IMPORT_EVENT));
}

/**
 * Saving a built-in chat as one file and making a new chat out of such a file. The core asks the Host
 * for the paths and checks the file, so this only says how it went.
 */
export function useNativeChatTransfer(): void {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const { currentSessionId, workingDirectory } = useSessionContext();

  useEffect(() => {
    const ask = async (kind: MessageType, payload: Record<string, unknown>, done: string) => {
      try {
        const answer = await send<TransferAnswer>(kind, payload, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
        if (answer?.status === 'ok') toast.success(done);
        else if (answer?.status === 'error') toast.error(t('nativeTransfer.failed', { error: answer.error ?? '' }));
      } catch (caught) {
        toast.error(t('nativeTransfer.failed', { error: caught instanceof Error ? caught.message : String(caught) }));
      }
    };
    const onExport = () => {
      if (!currentSessionId || !workingDirectory) return;
      void ask(
        MessageType.EXPORT_NATIVE_CHAT,
        { sessionId: currentSessionId, workingDir: workingDirectory },
        t('nativeTransfer.exported'),
      );
    };
    const onImport = () => void ask(MessageType.IMPORT_NATIVE_CHAT, {}, t('nativeTransfer.imported'));
    window.addEventListener(EXPORT_EVENT, onExport);
    window.addEventListener(IMPORT_EVENT, onImport);
    return () => {
      window.removeEventListener(EXPORT_EVENT, onExport);
      window.removeEventListener(IMPORT_EVENT, onImport);
    };
  }, [currentSessionId, send, t, workingDirectory]);
}
