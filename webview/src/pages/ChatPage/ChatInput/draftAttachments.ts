import {
  Attachment,
  AttachmentType,
  FileAttachment,
  FolderAttachment,
  ImageAttachment,
  TeamAttachment,
} from '@/types/attachment';

/**
 * A draft's attachments, kept under the same key as its text (`utils/chatDraft`).
 *
 * The text is in localStorage. Attachments are not: an image is megabytes of base64,
 * and localStorage holds about five in all. IndexedDB holds them across a restart;
 * where it is missing or a write fails, this visit's memory keeps them instead, and
 * a chip the user made is never lost to a storage error while the app is open.
 */
type Stored =
  | { type: AttachmentType.Image; fileName: string; mimeType: string; base64: string; size: number }
  | { type: AttachmentType.File; fileName: string; absolutePath: string; size?: number }
  | { type: AttachmentType.Folder; folderName: string; absolutePath: string }
  | { type: AttachmentType.Team; templateId: string; name: string };

const DATABASE = 'aibridge-drafts';
const STORE = 'attachments';

function toStored(attachment: Attachment): Stored | null {
  if (attachment instanceof ImageAttachment) {
    const { fileName, mimeType, base64, size } = attachment;
    return { type: AttachmentType.Image, fileName, mimeType, base64, size };
  }
  if (attachment instanceof FileAttachment) {
    const { fileName, absolutePath, size } = attachment;
    return { type: AttachmentType.File, fileName, absolutePath, size };
  }
  if (attachment instanceof FolderAttachment) {
    const { folderName, absolutePath } = attachment;
    return { type: AttachmentType.Folder, folderName, absolutePath };
  }
  if (attachment instanceof TeamAttachment) {
    const { templateId, name } = attachment;
    return { type: AttachmentType.Team, templateId, name };
  }
  return null;
}

function fromStored(stored: Stored): Attachment | null {
  switch (stored?.type) {
    case AttachmentType.Image:
      return new ImageAttachment(stored);
    case AttachmentType.File:
      return new FileAttachment(stored);
    case AttachmentType.Folder:
      return new FolderAttachment(stored);
    case AttachmentType.Team:
      return new TeamAttachment(stored);
    default:
      return null;
  }
}

let database: Promise<IDBDatabase | null> | null = null;

function openDatabase(): Promise<IDBDatabase | null> {
  database ??= new Promise((resolve) => {
    try {
      const request = indexedDB.open(DATABASE, 1);
      request.onupgradeneeded = () => {
        request.result.createObjectStore(STORE);
      };
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => resolve(null);
      request.onblocked = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
  return database;
}

function run<T>(mode: IDBTransactionMode, ask: (store: IDBObjectStore) => IDBRequest<T>, db: IDBDatabase): Promise<T> {
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(STORE, mode);
    const request = ask(transaction.objectStore(STORE));
    transaction.oncomplete = () => resolve(request.result);
    transaction.onerror = () => reject(transaction.error);
    transaction.onabort = () => reject(transaction.error);
  });
}

/** What IndexedDB could not take, for the rest of this visit. */
const unsaved = new Map<string, Stored[]>();
/** Writes run in order, so a chat left and reopened at once reads what it just wrote. */
let writes: Promise<unknown> = Promise.resolve();

export function saveDraftAttachments(key: string, attachments: readonly Attachment[]): void {
  const stored = attachments.map(toStored).filter((item): item is Stored => item !== null);
  writes = writes.then(async () => {
    const db = await openDatabase();
    try {
      if (!db) throw new Error('no database');
      await run<unknown>('readwrite', store => (stored.length ? store.put(stored, key) : store.delete(key)) as IDBRequest<unknown>, db);
      unsaved.delete(key);
    } catch {
      if (stored.length) unsaved.set(key, stored);
      else unsaved.delete(key);
    }
  });
}

export async function loadDraftAttachments(key: string): Promise<Attachment[]> {
  await writes;
  let stored = unsaved.get(key);
  if (!stored) {
    const db = await openDatabase();
    if (db) {
      try {
        stored = await run<Stored[] | undefined>('readonly', store => store.get(key), db);
      } catch {
        // Unreadable: the draft has its text, and no chips to bring back.
      }
    }
  }
  return Array.isArray(stored) ? stored.map(fromStored).filter((item): item is Attachment => item !== null) : [];
}

/** Test seam: this module keeps its connection and its memory between calls on purpose. */
export function resetDraftAttachmentsForTests(): void {
  database = null;
  unsaved.clear();
  writes = Promise.resolve();
}
