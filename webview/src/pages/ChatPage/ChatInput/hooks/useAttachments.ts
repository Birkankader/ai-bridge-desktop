import React, { useState, useCallback, useMemo } from 'react';
import { Attachment, ImageAttachment, FileAttachment, FolderAttachment, TeamAttachment, ATTACHMENT_LIMITS, isTeamAttachment } from '../../../../types';
import { useTranslation } from '@/i18n';
import { handOverDrop } from './pageDrop';

/** An image of a type an image attachment carries; any other file is attached by its path. */
function isAttachableImage(file: File): boolean {
  return (ATTACHMENT_LIMITS.ALLOWED_IMAGE_MIME_TYPES as readonly string[]).includes(file.type);
}

export interface UseAttachmentsReturn {
  attachments: Attachment[];
  addImageAttachment: (file: File) => Promise<void>;
  addFileAttachment: (absolutePath: string, fileName: string, size?: number) => void;
  addFolderAttachment: (absolutePath: string, folderName: string) => void;
  /** A message carries one team template: a new pick replaces the one before. */
  addTeamAttachment: (templateId: string, name: string) => void;
  /** Takes the picked team off the message (the picker's "No team"). */
  removeTeamAttachment: () => void;
  removeAttachment: (id: string) => void;
  clearAttachments: () => void;
  /** Puts a saved draft's attachments back, ahead of anything added while they loaded. */
  restoreAttachments: (restored: Attachment[]) => void;
  error: string | null;
  isDragOver: boolean;
  setIsDragOver: (v: boolean) => void;
  handlePaste: (e: React.ClipboardEvent<HTMLElement>) => void;
  handleDrop: (e: React.DragEvent) => void;
}

export function useAttachments({ enabled = true, imagesEnabled = true }: { enabled?: boolean; imagesEnabled?: boolean } = {}): UseAttachmentsReturn {
  const { t } = useTranslation('chat');
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [isDragOver, setIsDragOver] = useState(false);

  const addImageAttachment = useCallback(async (file: File) => {
    if (!enabled) { setError(t('native.attachmentsUnavailable')); return; }
    if (!imagesEnabled) { setError(t('native.imagesUnavailable')); return; }
    // Clear previous error
    setError(null);

    // Validate MIME type
    if (!ATTACHMENT_LIMITS.ALLOWED_IMAGE_MIME_TYPES.includes(file.type as (typeof ATTACHMENT_LIMITS.ALLOWED_IMAGE_MIME_TYPES)[number])) {
      setError(t('chatInput.attachments.errors.unsupportedType', { type: file.type || 'unknown' }));
      setTimeout(() => setError(null), 3000);
      return;
    }

    // Validate file size
    if (file.size > ATTACHMENT_LIMITS.MAX_FILE_SIZE) {
      const sizeMB = (file.size / (1024 * 1024)).toFixed(1);
      const maxMB = ATTACHMENT_LIMITS.MAX_FILE_SIZE / (1024 * 1024);
      setError(t('chatInput.attachments.errors.tooLarge', { size: sizeMB, max: maxMB }));
      setTimeout(() => setError(null), 3000);
      return;
    }

    // Read file as base64
    const base64 = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => {
        const dataUrl = reader.result as string;
        // Strip "data:image/png;base64," prefix
        const base64Data = dataUrl.split(',')[1];
        resolve(base64Data);
      };
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(file);
    });

    const attachment = new ImageAttachment({
      fileName: file.name || 'image.png',
      mimeType: file.type,
      base64,
      size: file.size,
    });

    setAttachments((prev) => [...prev, attachment]);
  }, [t, enabled, imagesEnabled]);

  const addFileAttachment = useCallback((absolutePath: string, fileName: string, size?: number) => {
    if (!enabled) { setError(t('native.attachmentsUnavailable')); return; }
    const attachment = new FileAttachment({ fileName, absolutePath, size });
    setAttachments((prev) => {
      if (prev.some((att) => att instanceof FileAttachment && att.absolutePath === attachment.absolutePath)) {
        return prev;
      }
      return [...prev, attachment];
    });
  }, [enabled, t]);

  const addFolderAttachment = useCallback((absolutePath: string, folderName: string) => {
    if (!enabled) { setError(t('native.attachmentsUnavailable')); return; }
    const attachment = new FolderAttachment({ folderName, absolutePath });
    setAttachments((prev) => {
      if (prev.some((att) => att instanceof FolderAttachment && att.absolutePath === attachment.absolutePath)) {
        return prev;
      }
      return [...prev, attachment];
    });
  }, [enabled, t]);

  const addTeamAttachment = useCallback((templateId: string, name: string) => {
    if (!enabled) { setError(t('native.attachmentsUnavailable')); return; }
    const attachment = new TeamAttachment({ templateId, name });
    setAttachments((prev) => [...prev.filter((att) => !isTeamAttachment(att)), attachment]);
  }, [enabled, t]);

  const removeTeamAttachment = useCallback(() => {
    setAttachments((prev) => prev.filter((att) => !isTeamAttachment(att)));
  }, []);

  const removeAttachment = useCallback((id: string) => {
    setAttachments((prev) => prev.filter((a) => a.id !== id));
  }, []);

  const clearAttachments = useCallback(() => {
    setAttachments([]);
    setError(null);
  }, []);

  const restoreAttachments = useCallback((restored: Attachment[]) => {
    // A message carries one team, and the one picked after the draft was saved is the newer choice.
    setAttachments((prev) => {
      const teams = restored.filter(isTeamAttachment);
      const keptTeam = prev.some(isTeamAttachment) ? undefined : teams[teams.length - 1];
      return [...restored.filter((att) => !isTeamAttachment(att) || att === keptTeam), ...prev];
    });
  }, []);

  const handlePaste = useCallback(async (e: React.ClipboardEvent<HTMLElement>) => {
    const items = e.clipboardData?.items;
    if (!items) return;

    const imageFiles: File[] = [];
    for (const item of Array.from(items)) {
      if (item.kind === 'file' && item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) imageFiles.push(file);
      }
    }

    if (imageFiles.length === 0) return; // Text paste keeps the default behavior

    e.preventDefault(); // Block the default behavior only when there are images
    for (const file of imageFiles) {
      await addImageAttachment(file);
    }
  }, [addImageAttachment]);

  const handleDrop = useCallback(async (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragOver(false);

    // Images the model can take are attached as images. Every other file and folder is attached by
    // its path, which arrives from the host as NATIVE_DROP_ENTRIES: on Windows for the files handed
    // over here (`handOverDrop`, before anything is awaited, while the items still exist); on Linux
    // and macOS the host took the drop itself. Reading names off `dataTransfer` here would attach a
    // file twice, under two different strings.
    const files = Array.from(e.dataTransfer.files);
    handOverDrop(e.dataTransfer, (file) => !isAttachableImage(file));
    for (const file of files) {
      if (isAttachableImage(file)) {
        await addImageAttachment(file);
      }
    }
  }, [addImageAttachment, setIsDragOver]);

  return useMemo(() => ({
    attachments,
    addImageAttachment,
    addFileAttachment,
    addFolderAttachment,
    addTeamAttachment,
    removeTeamAttachment,
    removeAttachment,
    clearAttachments,
    restoreAttachments,
    error,
    isDragOver,
    setIsDragOver,
    handlePaste,
    handleDrop,
  }), [attachments, addImageAttachment, addFileAttachment, addFolderAttachment, addTeamAttachment, removeTeamAttachment, removeAttachment, clearAttachments, restoreAttachments, error, isDragOver, setIsDragOver, handlePaste, handleDrop]);
}
