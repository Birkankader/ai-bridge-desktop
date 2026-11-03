import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, renderHook, waitFor } from '@testing-library/react';
import { useState } from 'react';
import { FileAttachment, FolderAttachment, ImageAttachment, type Attachment } from '@/types/attachment';
import { loadDraftAttachments, resetDraftAttachmentsForTests, saveDraftAttachments } from '../draftAttachments';
import { useDraftAttachments } from '../hooks/useDraftAttachments';
import { draftKeyOf } from '@/utils/chatDraft';

/** IndexedDB as this module uses it: one store, keyed puts, requests that answer later. */
function fakeIndexedDb(options: { failWrites?: boolean } = {}) {
  const rows = new Map<string, unknown>();
  const later = (work: () => void) => setTimeout(work, 0);
  const database = {
    createObjectStore: () => {},
    transaction: () => {
      const transaction: Record<string, unknown> = { error: new Error('refused') };
      const finish = () => later(() => {
        if (options.failWrites) (transaction.onerror as () => void)?.();
        else (transaction.oncomplete as () => void)?.();
      });
      transaction.objectStore = () => ({
        put: (value: unknown, key: string) => {
          if (!options.failWrites) rows.set(key, value);
          finish();
          return {};
        },
        delete: (key: string) => {
          rows.delete(key);
          finish();
          return {};
        },
        get: (key: string) => {
          const request = { result: rows.get(key) };
          later(() => (transaction.oncomplete as () => void)?.());
          return request;
        },
      });
      return transaction;
    },
  };
  return {
    rows,
    open: () => {
      const request: Record<string, unknown> = { result: database };
      later(() => {
        (request.onupgradeneeded as () => void)?.();
        (request.onsuccess as () => void)?.();
      });
      return request;
    },
  };
}

const image = () => new ImageAttachment({ fileName: 'a.png', mimeType: 'image/png', base64: 'QUJD', size: 3 });
const file = () => new FileAttachment({ fileName: 'b.txt', absolutePath: '/work/b.txt', size: 9 });
const folder = () => new FolderAttachment({ folderName: 'src', absolutePath: '/work/src' });

beforeEach(() => {
  resetDraftAttachmentsForTests();
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe('the store', () => {
  it('brings every kind of attachment back from IndexedDB, also after a restart', async () => {
    const db = fakeIndexedDb();
    vi.stubGlobal('indexedDB', db);
    saveDraftAttachments('k', [image(), file(), folder()]);
    await loadDraftAttachments('k');
    resetDraftAttachmentsForTests();

    const [first, second, third] = await loadDraftAttachments('k');
    expect(first).toBeInstanceOf(ImageAttachment);
    expect((first as ImageAttachment).base64).toBe('QUJD');
    expect((first as ImageAttachment).dataUrl).toBe('data:image/png;base64,QUJD');
    expect(second).toBeInstanceOf(FileAttachment);
    expect((second as FileAttachment).absolutePath).toBe('/work/b.txt');
    expect(third).toBeInstanceOf(FolderAttachment);
    expect((third as FolderAttachment).absolutePath).toBe('/work/src/');
  });

  it('an empty list removes the draft\'s row', async () => {
    const db = fakeIndexedDb();
    vi.stubGlobal('indexedDB', db);
    saveDraftAttachments('k', [file()]);
    await loadDraftAttachments('k');
    expect(db.rows.has('k')).toBe(true);
    saveDraftAttachments('k', []);
    expect(await loadDraftAttachments('k')).toEqual([]);
    expect(db.rows.has('k')).toBe(false);
  });

  it('reads its own write when a chat is left and reopened at once', async () => {
    vi.stubGlobal('indexedDB', fakeIndexedDb());
    saveDraftAttachments('k', [file()]);
    saveDraftAttachments('k', [file(), folder()]);
    expect(await loadDraftAttachments('k')).toHaveLength(2);
  });

  it('keeps them in memory for this visit where IndexedDB is missing', async () => {
    saveDraftAttachments('k', [file()]);
    expect(await loadDraftAttachments('k')).toHaveLength(1);
    expect(await loadDraftAttachments('other')).toEqual([]);
    saveDraftAttachments('k', []);
    expect(await loadDraftAttachments('k')).toEqual([]);
  });

  it('keeps them in memory when a write fails', async () => {
    vi.stubGlobal('indexedDB', fakeIndexedDb({ failWrites: true }));
    saveDraftAttachments('k', [file()]);
    expect(await loadDraftAttachments('k')).toHaveLength(1);
  });
});

describe('useDraftAttachments', () => {
  const isNew = (id: string) => id.startsWith('new-');

  function composer(initial: { sessionId: string | null }) {
    return renderHook(({ sessionId }: { sessionId: string | null }) => {
      const [attachments, setAttachments] = useState<Attachment[]>([]);
      useDraftAttachments({
        sessionId,
        workingDirectory: '/work',
        isNewlyCreatedSession: isNew,
        attachments,
        restoreAttachments: restored => setAttachments(prev => [...restored, ...prev]),
        clearAttachments: () => setAttachments([]),
      });
      return { attachments, setAttachments };
    }, { initialProps: initial });
  }

  const names = (list: Attachment[]) => list.map(item => item.displayLabel);

  it('a chat gets its chips back after the user was somewhere else', async () => {
    const view = composer({ sessionId: 'a' });
    await waitFor(() => expect(view.result.current.attachments).toEqual([]));
    await act(async () => {
      await loadDraftAttachments(draftKeyOf('a', '/work'));
      view.result.current.setAttachments([file()]);
    });

    view.rerender({ sessionId: 'b' });
    await waitFor(() => expect(view.result.current.attachments).toEqual([]));
    await act(async () => {
      await loadDraftAttachments(draftKeyOf('b', '/work'));
    });

    view.rerender({ sessionId: 'a' });
    await waitFor(() => expect(names(view.result.current.attachments)).toEqual(['b.txt']));
  });

  it('does not write the last chat\'s chips into the next chat\'s draft', async () => {
    saveDraftAttachments(draftKeyOf('b', '/work'), [folder()]);
    const view = composer({ sessionId: 'a' });
    await act(async () => {
      await loadDraftAttachments(draftKeyOf('a', '/work'));
      view.result.current.setAttachments([file()]);
    });
    view.rerender({ sessionId: 'b' });
    await waitFor(() => expect(names(view.result.current.attachments)).toEqual(['src/']));
    expect(names(await loadDraftAttachments(draftKeyOf('b', '/work')))).toEqual(['src/']);
  });

  it('a new chat has a draft before it has an id', async () => {
    const view = composer({ sessionId: null });
    await act(async () => {
      await loadDraftAttachments(draftKeyOf(null, '/work'));
      view.result.current.setAttachments([file()]);
    });
    await waitFor(async () => expect(await loadDraftAttachments(draftKeyOf(null, '/work'))).toHaveLength(1));
    view.unmount();

    const again = composer({ sessionId: null });
    await waitFor(() => expect(names(again.result.current.attachments)).toEqual(['b.txt']));
  });

  it('opening another chat from a new chat leaves the new chat\'s draft in place', async () => {
    const view = composer({ sessionId: null });
    await act(async () => {
      await loadDraftAttachments(draftKeyOf(null, '/work'));
      view.result.current.setAttachments([file()]);
    });
    view.rerender({ sessionId: 'existing' });
    await waitFor(() => expect(view.result.current.attachments).toEqual([]));
    expect(await loadDraftAttachments(draftKeyOf(null, '/work'))).toHaveLength(1);
  });

  it('the first send of a new chat ends its draft and leaves the chips to the send', async () => {
    const view = composer({ sessionId: null });
    await act(async () => {
      await loadDraftAttachments(draftKeyOf(null, '/work'));
      view.result.current.setAttachments([file()]);
    });
    view.rerender({ sessionId: 'new-1' });
    expect(names(view.result.current.attachments)).toEqual(['b.txt']);
    expect(await loadDraftAttachments(draftKeyOf(null, '/work'))).toEqual([]);
    await act(async () => {
      view.result.current.setAttachments([]);
    });
    expect(await loadDraftAttachments(draftKeyOf('new-1', '/work'))).toEqual([]);
  });
});
