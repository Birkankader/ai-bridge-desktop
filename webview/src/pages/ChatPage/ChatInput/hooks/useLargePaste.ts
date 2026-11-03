import { useCallback } from 'react';
import toast from 'react-hot-toast';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { ATTACHMENT_LIMITS } from '@/types/attachment';

/** Text from here on is an attachment; up to here the box lays it out without trouble. */
export const LARGE_PASTE_CHARACTERS = 32 * 1024;

export function isLargePaste(text: string): boolean {
  return text.length >= LARGE_PASTE_CHARACTERS;
}

interface SavedPaste {
  status?: string;
  error?: string;
  path?: string;
  fileName?: string;
}

type Send = <T>(type: MessageType, payload: Record<string, unknown>) => Promise<T>;

/**
 * Saves pasted text through the core and attaches the file, which is what every agent
 * reads an attachment from. Nothing goes into the box on failure: pasting megabytes
 * into it is what this prevents, and the clipboard still holds the text.
 */
export function useLargePaste(send: Send, addFileAttachment: (absolutePath: string, fileName: string, size?: number) => void) {
  const { t } = useTranslation('chat');
  return useCallback(async (text: string) => {
    const size = new Blob([text]).size;
    if (size > ATTACHMENT_LIMITS.MAX_FILE_SIZE) {
      toast.error(t('chatInput.attachments.errors.tooLarge', {
        size: (size / (1024 * 1024)).toFixed(1),
        max: ATTACHMENT_LIMITS.MAX_FILE_SIZE / (1024 * 1024),
      }));
      return;
    }
    try {
      const saved = await send<SavedPaste>(MessageType.SAVE_PASTED_TEXT, { text });
      if (saved?.status !== 'ok' || !saved.path) throw new Error(saved?.error ?? 'no path in the answer');
      addFileAttachment(saved.path, saved.fileName ?? 'pasted-text.txt', size);
    } catch (error) {
      console.error('[useLargePaste] Failed to save a paste:', error);
      toast.error(t('pasteAttachment.failed'));
    }
  }, [send, addFileAttachment, t]);
}
