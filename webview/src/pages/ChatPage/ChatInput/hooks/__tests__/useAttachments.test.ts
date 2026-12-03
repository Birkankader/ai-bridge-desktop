import type React from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { useAttachments } from '../useAttachments';
import { i18n } from '@/i18n';
import {
  ATTACHMENT_LIMITS,
  FileAttachment,
  FolderAttachment,
  ImageAttachment,
  TeamAttachment,
  isTeamAttachment,
  type Attachment,
} from '@/types';

const PNG_BYTES = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const PNG_BASE64 = btoa(String.fromCharCode(...PNG_BYTES));

function pngFile(name = 'a.png'): File {
  return new File([PNG_BYTES], name, { type: 'image/png' });
}

/** jsdom builds the File from real bytes; claiming a size avoids allocating megabytes for the limit checks. */
function fileClaiming(size: number, type = 'image/png'): File {
  const file = new File([PNG_BYTES], 'big.png', { type });
  Object.defineProperty(file, 'size', { value: size });
  return file;
}

function clipboardEvent(items: Array<{ kind: string; type: string; file?: File | null }> | undefined) {
  const preventDefault = vi.fn();
  const event = {
    clipboardData: items && { items: items.map(item => ({ kind: item.kind, type: item.type, getAsFile: () => item.file ?? null })) },
    preventDefault,
  } as unknown as React.ClipboardEvent<HTMLElement>;
  return { event, preventDefault };
}

function dropEvent(files: File[], folders: Array<{ handle: unknown }> = []) {
  const preventDefault = vi.fn();
  const items = [
    ...files.map(file => ({ kind: 'file', getAsFile: () => file, webkitGetAsEntry: () => ({ isDirectory: false }) })),
    ...folders.map(folder => ({
      kind: 'file',
      getAsFile: () => new File([], 'folder'),
      webkitGetAsEntry: () => ({ isDirectory: true }),
      getAsFileSystemHandle: () => Promise.resolve(folder.handle),
    })),
    { kind: 'string', getAsFile: () => null },
  ];
  const event = { preventDefault, dataTransfer: { files, items } } as unknown as React.DragEvent;
  return { event, preventDefault };
}

/** WebView2's host object, as the desktop app on Windows has it. */
function withWebView2() {
  const post = vi.fn();
  (window as unknown as { chrome?: unknown }).chrome = { webview: { postMessageWithAdditionalObjects: post } };
  return post;
}

/** handlePaste/handleDrop are async although typed void; wait for them like the browser would. */
async function run(action: () => unknown) {
  await act(async () => { await action(); });
}

afterEach(() => {
  vi.useRealTimers();
});

describe('useAttachments - image validation', () => {
  it('rejects an unsupported type with an error that names it, and adds nothing', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(new File(['<svg/>'], 'logo.svg', { type: 'image/svg+xml' })));

    expect(result.current.error).toBe('Unsupported file type: image/svg+xml');
    expect(result.current.attachments).toEqual([]);
  });

  it('reports "unknown" when the file has no type at all', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(new File(['x'], 'mystery', { type: '' })));

    expect(result.current.error).toBe('Unsupported file type: unknown');
  });

  it('clears the error by itself after 3 seconds', async () => {
    vi.useFakeTimers();
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(new File(['x'], 'a.bmp', { type: 'image/bmp' })));
    expect(result.current.error).not.toBeNull();

    act(() => { vi.advanceTimersByTime(2_999); });
    expect(result.current.error).not.toBeNull();

    act(() => { vi.advanceTimersByTime(1); });
    expect(result.current.error).toBeNull();
  });

  it('rejects a file over the size limit with the sizes in megabytes', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(fileClaiming(12 * 1024 * 1024)));

    expect(result.current.error).toBe('File too large: 12.0MB (max 10MB)');
    expect(result.current.attachments).toEqual([]);
  });

  it('accepts a file of exactly the size limit', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(fileClaiming(ATTACHMENT_LIMITS.MAX_FILE_SIZE)));

    expect(result.current.error).toBeNull();
    expect(result.current.attachments).toHaveLength(1);
  });

  it('rejects a file one byte over the limit', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(fileClaiming(ATTACHMENT_LIMITS.MAX_FILE_SIZE + 1)));

    expect(result.current.error).toMatch(/^File too large/);
    expect(result.current.attachments).toEqual([]);
  });

  it.each(ATTACHMENT_LIMITS.ALLOWED_IMAGE_MIME_TYPES)('accepts %s', async mimeType => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(new File([PNG_BYTES], 'x', { type: mimeType })));

    expect(result.current.error).toBeNull();
    expect(result.current.attachments).toHaveLength(1);
  });

  it('starts a new attempt with a clean error', async () => {
    const { result } = renderHook(() => useAttachments());
    await run(() => result.current.addImageAttachment(new File(['x'], 'a.bmp', { type: 'image/bmp' })));
    expect(result.current.error).not.toBeNull();

    await run(() => result.current.addImageAttachment(pngFile()));

    expect(result.current.error).toBeNull();
    expect(result.current.attachments).toHaveLength(1);
  });
});

describe('useAttachments - adding an image', () => {
  it('reads a valid PNG into one image attachment with its base64 data', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(pngFile('shot.png')));

    expect(result.current.attachments).toHaveLength(1);
    const [attachment] = result.current.attachments;
    expect(attachment).toBeInstanceOf(ImageAttachment);
    const image = attachment as ImageAttachment;
    expect(image.fileName).toBe('shot.png');
    expect(image.mimeType).toBe('image/png');
    expect(image.base64).toBe(PNG_BASE64);
    expect(image.size).toBe(PNG_BYTES.length);
    expect(image.dataUrl).toBe(`data:image/png;base64,${PNG_BASE64}`);
  });

  it('refuses an image when the composer capability is off and accepts it when on', async () => {
    const off = renderHook(() => useAttachments({ enabled: false }));
    await run(() => off.result.current.addImageAttachment(pngFile('shot.png')));
    expect(off.result.current.attachments).toHaveLength(0);
    expect(off.result.current.error).not.toBeNull();

    const on = renderHook(() => useAttachments({ enabled: true }));
    await run(() => on.result.current.addImageAttachment(pngFile('shot.png')));
    expect(on.result.current.attachments).toHaveLength(1);
  });

  it('names a nameless image "image.png"', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(new File([PNG_BYTES], '', { type: 'image/png' })));

    expect((result.current.attachments[0] as ImageAttachment).fileName).toBe('image.png');
  });

  it('keeps several images, each with its own id', async () => {
    const { result } = renderHook(() => useAttachments());

    await run(() => result.current.addImageAttachment(pngFile('one.png')));
    await run(() => result.current.addImageAttachment(pngFile('two.png')));

    expect(result.current.attachments.map(attachment => attachment.displayLabel)).toEqual(['one.png', 'two.png']);
    expect(new Set(result.current.attachments.map(attachment => attachment.id)).size).toBe(2);
  });
});

describe('useAttachments - files and folders', () => {
  it('adds a file once, however often the same path is dropped', () => {
    const { result } = renderHook(() => useAttachments());

    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts', 10));
    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts', 10));

    expect(result.current.attachments).toHaveLength(1);
    expect(result.current.attachments[0]).toBeInstanceOf(FileAttachment);
    expect((result.current.attachments[0] as FileAttachment).absolutePath).toBe('/p/a.ts');
  });

  it('keeps files at different paths apart, even when their names match', () => {
    const { result } = renderHook(() => useAttachments());

    act(() => result.current.addFileAttachment('/p/one/index.ts', 'index.ts'));
    act(() => result.current.addFileAttachment('/p/two/index.ts', 'index.ts'));

    expect(result.current.attachments).toHaveLength(2);
  });

  it('adds a folder once, whether or not the path ends in a separator', () => {
    const { result } = renderHook(() => useAttachments());

    act(() => result.current.addFolderAttachment('/p/src', 'src'));
    act(() => result.current.addFolderAttachment('/p/src/', 'src'));

    expect(result.current.attachments).toHaveLength(1);
    expect(result.current.attachments[0]).toBeInstanceOf(FolderAttachment);
    expect((result.current.attachments[0] as FolderAttachment).absolutePath).toBe('/p/src/');
  });

  it('treats a file and a folder at the same path as two attachments', () => {
    const { result } = renderHook(() => useAttachments());

    act(() => result.current.addFileAttachment('/p/src', 'src'));
    act(() => result.current.addFolderAttachment('/p/src', 'src'));

    expect(result.current.attachments).toHaveLength(2);
  });
});

describe('useAttachments - removing', () => {
  it('removes only the attachment with the given id', () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts'));
    act(() => result.current.addFileAttachment('/p/b.ts', 'b.ts'));
    const [first, second] = result.current.attachments;

    act(() => result.current.removeAttachment(first!.id));

    expect(result.current.attachments).toEqual([second]);
  });

  it('ignores an unknown id', () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts'));

    act(() => result.current.removeAttachment('nope'));

    expect(result.current.attachments).toHaveLength(1);
  });

  it('lets a removed file be attached again', () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts'));
    act(() => result.current.removeAttachment(result.current.attachments[0]!.id));

    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts'));

    expect(result.current.attachments).toHaveLength(1);
  });

  it('clearAttachments empties the list and the pending error', async () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.addFileAttachment('/p/a.ts', 'a.ts'));
    await run(() => result.current.addImageAttachment(new File(['x'], 'a.bmp', { type: 'image/bmp' })));
    expect(result.current.attachments).toHaveLength(1);
    expect(result.current.error).not.toBeNull();

    act(() => result.current.clearAttachments());

    expect(result.current.attachments).toEqual([]);
    expect(result.current.error).toBeNull();
  });
});

describe('useAttachments - paste', () => {
  it('adds a pasted image and keeps the browser from also pasting it as text', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event, preventDefault } = clipboardEvent([{ kind: 'file', type: 'image/png', file: pngFile('clip.png') }]);

    await run(() => result.current.handlePaste(event));

    expect(preventDefault).toHaveBeenCalledOnce();
    expect(result.current.attachments).toHaveLength(1);
    expect((result.current.attachments[0] as ImageAttachment).fileName).toBe('clip.png');
  });

  it('adds every image of a multi-image paste', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event } = clipboardEvent([
      { kind: 'file', type: 'image/png', file: pngFile('one.png') },
      { kind: 'file', type: 'image/png', file: pngFile('two.png') },
    ]);

    await run(() => result.current.handlePaste(event));

    expect(result.current.attachments).toHaveLength(2);
  });

  it('leaves a plain-text paste alone: no attachment, default behaviour kept', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event, preventDefault } = clipboardEvent([{ kind: 'string', type: 'text/plain' }]);

    await run(() => result.current.handlePaste(event));

    expect(preventDefault).not.toHaveBeenCalled();
    expect(result.current.attachments).toEqual([]);
  });

  it('leaves a pasted non-image file alone', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event, preventDefault } = clipboardEvent([
      { kind: 'file', type: 'application/pdf', file: new File(['%PDF'], 'a.pdf', { type: 'application/pdf' }) },
    ]);

    await run(() => result.current.handlePaste(event));

    expect(preventDefault).not.toHaveBeenCalled();
    expect(result.current.attachments).toEqual([]);
  });

  it('ignores a paste without clipboard data', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event, preventDefault } = clipboardEvent(undefined);

    await run(() => result.current.handlePaste(event));

    expect(preventDefault).not.toHaveBeenCalled();
    expect(result.current.attachments).toEqual([]);
  });

  it('does not block the paste when the clipboard image cannot be read as a file', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event, preventDefault } = clipboardEvent([{ kind: 'file', type: 'image/png', file: null }]);

    await run(() => result.current.handlePaste(event));

    expect(preventDefault).not.toHaveBeenCalled();
    expect(result.current.attachments).toEqual([]);
  });

  it('still validates a pasted image like any other', async () => {
    const { result } = renderHook(() => useAttachments());
    const { event } = clipboardEvent([{ kind: 'file', type: 'image/png', file: fileClaiming(ATTACHMENT_LIMITS.MAX_FILE_SIZE * 2) }]);

    await run(() => result.current.handlePaste(event));

    expect(result.current.error).toMatch(/^File too large/);
    expect(result.current.attachments).toEqual([]);
  });
});

describe('useAttachments - drop', () => {
  it('adds dropped images, skips other files, and ends the drag-over state', async () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.setIsDragOver(true));
    expect(result.current.isDragOver).toBe(true);
    const { event, preventDefault } = dropEvent([pngFile('drop.png'), new File(['hello'], 'notes.txt', { type: 'text/plain' })]);

    await run(() => result.current.handleDrop(event));

    expect(preventDefault).toHaveBeenCalledOnce();
    expect(result.current.isDragOver).toBe(false);
    expect(result.current.attachments).toHaveLength(1);
    expect((result.current.attachments[0] as ImageAttachment).fileName).toBe('drop.png');
  });

  describe('on Windows', () => {
    afterEach(() => {
      delete (window as unknown as { chrome?: unknown }).chrome;
    });

    it('hands every dropped file but an image, and every folder, to the host for their paths', async () => {
      const post = withWebView2();
      const { result } = renderHook(() => useAttachments());
      const notes = new File(['hello'], 'notes.txt', { type: 'text/plain' });
      const report = new File(['%PDF'], 'report.pdf', { type: 'application/pdf' });
      const folder = { kind: 'directory', name: 'src' };
      const { event } = dropEvent([pngFile('drop.png'), notes, report], [{ handle: folder }]);

      await run(() => result.current.handleDrop(event));

      expect(post).toHaveBeenCalledOnce();
      expect(post).toHaveBeenCalledWith('{"aiBridgeNativeDrop":true}', [notes, report, folder]);
      // The image is the page's own: an image attachment, not a path.
      expect(result.current.attachments).toHaveLength(1);
      expect((result.current.attachments[0] as ImageAttachment).fileName).toBe('drop.png');
    });

    it('hands an image of a type an image attachment does not carry over by its path', async () => {
      const post = withWebView2();
      const { result } = renderHook(() => useAttachments());
      const bitmap = new File(['BM'], 'scan.bmp', { type: 'image/bmp' });
      const { event } = dropEvent([bitmap]);

      await run(() => result.current.handleDrop(event));

      expect(post).toHaveBeenCalledWith('{"aiBridgeNativeDrop":true}', [bitmap]);
      expect(result.current.error).toBeNull();
    });

    it("holds back Tauri's one refusal of the drop message and no other console error", async () => {
      withWebView2();
      const errors = vi.fn();
      const original = console.error;
      console.error = errors;
      try {
        const { result } = renderHook(() => useAttachments());
        await run(() => result.current.handleDrop(dropEvent([new File(['x'], 'a.txt', { type: 'text/plain' })]).event));

        console.error('JSON error: missing field `cmd` at line 1 column 27');
        console.error('JSON error: missing field `cmd` at line 1 column 27');
        console.error('something else');

        expect(errors.mock.calls).toEqual([['JSON error: missing field `cmd` at line 1 column 27'], ['something else']]);
        expect(console.error).toBe(errors);
      } finally {
        console.error = original;
      }
    });

    it('posts nothing when only images were dropped', async () => {
      const post = withWebView2();
      const { result } = renderHook(() => useAttachments());

      await run(() => result.current.handleDrop(dropEvent([pngFile()]).event));

      expect(post).not.toHaveBeenCalled();
      expect(result.current.attachments).toHaveLength(1);
    });
  });
});

describe('useAttachments - language', () => {
  afterEach(async () => {
    await i18n.changeLanguage('en');
  });

  it('words a validation error in the language that is active when the file is added', async () => {
    const { result } = renderHook(() => useAttachments());
    await act(() => i18n.changeLanguage('tr'));

    await run(() => result.current.addImageAttachment(new File(['x'], 'pic.bmp', { type: 'image/bmp' })));
    expect(result.current.error).toBe('Desteklenmeyen dosya türü: image/bmp');

    await run(() => result.current.addImageAttachment(fileClaiming(ATTACHMENT_LIMITS.MAX_FILE_SIZE * 2)));
    expect(result.current.error).toMatch(/^Dosya çok büyük/);
  });
});

describe('useAttachments - restoring a draft', () => {
  const teamIds = (list: Attachment[]) => list.filter(isTeamAttachment).map(team => team.templateId);

  it('keeps the team picked meanwhile over the one the draft had, so a message never carries two', () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.addTeamAttachment('picked', 'Picked'));
    act(() => result.current.restoreAttachments([
      new TeamAttachment({ templateId: 'draft', name: 'Draft team' }),
      new FileAttachment({ fileName: 'a.ts', absolutePath: '/a.ts' }),
    ]));
    expect(teamIds(result.current.attachments)).toEqual(['picked']);
    // The draft's other chips still come back.
    expect(result.current.attachments.some(att => att instanceof FileAttachment)).toBe(true);
  });

  it('brings the team of the draft back when nothing else was picked', () => {
    const { result } = renderHook(() => useAttachments());
    act(() => result.current.restoreAttachments([new TeamAttachment({ templateId: 'draft', name: 'Draft team' })]));
    expect(teamIds(result.current.attachments)).toEqual(['draft']);
  });
});
