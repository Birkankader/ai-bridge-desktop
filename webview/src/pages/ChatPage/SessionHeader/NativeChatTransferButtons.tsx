import { useEffect } from 'react';
import toast from 'react-hot-toast';
import { ArrowDownOnSquareStackIcon, ArrowUpOnSquareStackIcon } from '@heroicons/react/24/outline';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

interface TransferAnswer {
  status?: 'ok' | 'cancelled' | 'error';
  error?: string;
}

const EXPORT_EVENT = 'export-native-chat';
const IMPORT_EVENT = 'import-native-chat';

/** The dock icon and the ⋮ row ask, wherever they are drawn; the chat page answers. */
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

const BUTTON = 'p-1 rounded text-text-secondary transition-colors hover:bg-surface-hover hover:text-text-primary';

/** Only a chat of the built-in agent has a journal to save, and it needs an id. */
export function ExportNativeChatButton() {
  const { t } = useTranslation('chat');
  const { currentSessionId } = useSessionContext();
  const harness = useChatHarness();
  if (harness !== 'native' || !currentSessionId) return null;
  const label = t('nativeTransfer.export');
  return (
    <button type="button" onClick={requestNativeChatExport} className={BUTTON} title={label} aria-label={label}>
      <ArrowDownOnSquareStackIcon className="w-5 h-5" />
    </button>
  );
}

export function ImportNativeChatButton() {
  const { t } = useTranslation('chat');
  const label = t('nativeTransfer.import');
  return (
    <button type="button" onClick={requestNativeChatImport} className={BUTTON} title={label} aria-label={label}>
      <ArrowUpOnSquareStackIcon className="w-5 h-5" />
    </button>
  );
}
