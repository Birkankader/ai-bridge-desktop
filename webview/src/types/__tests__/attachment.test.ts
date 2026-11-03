import { describe, it, expect } from 'vitest';
import { FileAttachment, FolderAttachment, ImageAttachment, attachmentFromPayload } from '../attachment';

describe('FolderAttachment', () => {
  describe('absolutePath normalization', () => {
    it('preserves a path already ending with forward slash', () => {
      const att = new FolderAttachment({ folderName: 'src', absolutePath: '/home/user/src/' });
      expect(att.absolutePath).toBe('/home/user/src/');
    });

    it('appends forward slash to a unix path with no trailing separator', () => {
      const att = new FolderAttachment({ folderName: 'src', absolutePath: '/home/user/src' });
      expect(att.absolutePath).toBe('/home/user/src/');
    });

    it('preserves a path already ending with backslash (Windows)', () => {
      const att = new FolderAttachment({
        folderName: 'src',
        absolutePath: 'C:\\Users\\proj\\src\\',
      });
      // Must end with the same backslash — no mixed separator added
      expect(att.absolutePath).toBe('C:\\Users\\proj\\src\\');
    });

    it('appends backslash to a Windows path with no trailing separator, no mixed separator', () => {
      const att = new FolderAttachment({
        folderName: 'src',
        absolutePath: 'C:\\Users\\proj\\src',
      });
      // Must not produce C:\Users\proj\src/ (mixed)
      expect(att.absolutePath).not.toMatch(/\\\/$/);
      expect(att.absolutePath).not.toMatch(/\/\\$/);
      // Path should end with a separator (either / or \)
      expect(att.absolutePath).toMatch(/[/\\]$/);
    });

    it('does not produce mixed separators for a Windows path', () => {
      const att = new FolderAttachment({
        folderName: 'src',
        absolutePath: 'C:\\Users\\proj\\src',
      });
      // The result must not be "C:\Users\proj\src/" (backslash body + forward slash tail)
      expect(att.absolutePath).not.toBe('C:\\Users\\proj\\src/');
    });

    it('normalizes a mixed-separator Windows path consistently', () => {
      // Edge case: someone passes an already-mixed path
      const att = new FolderAttachment({
        folderName: 'src',
        absolutePath: 'C:\\Users/proj\\src',
      });
      // Must end with exactly one separator and not append a second one if already present
      expect(att.absolutePath).toMatch(/[/\\]$/);
      // Must not end with two separators
      expect(att.absolutePath).not.toMatch(/[/\\]{2}$/);
    });

    it('stores folderName unchanged', () => {
      const att = new FolderAttachment({
        folderName: 'my-folder',
        absolutePath: '/some/path',
      });
      expect(att.folderName).toBe('my-folder');
    });
  });
});

describe('attachmentFromPayload', () => {
  it('rebuilds each kind with the payload it was sent with', () => {
    const payloads = [
      { type: 'image', fileName: 'shot.png', mimeType: 'image/png', base64: 'aGVsbG8=' },
      { type: 'file', fileName: 'main.rs', absolutePath: 'D:\\project\\main.rs' },
      { type: 'folder', folderName: 'src', absolutePath: '/home/user/src/' },
    ];
    const rebuilt = payloads.map(attachmentFromPayload);
    expect(rebuilt.map(attachment => ({ ...attachment!.toPayload() }))).toEqual(payloads);
    expect(rebuilt[0]).toBeInstanceOf(ImageAttachment);
    expect((rebuilt[0] as ImageAttachment).size).toBe(6);
    expect(rebuilt[1]).toBeInstanceOf(FileAttachment);
    expect(rebuilt[2]).toBeInstanceOf(FolderAttachment);
  });

  it('leaves out what is not a known attachment with its data', () => {
    expect(attachmentFromPayload(null)).toBeNull();
    expect(attachmentFromPayload('file')).toBeNull();
    expect(attachmentFromPayload({ type: 'video', absolutePath: '/a.mp4' })).toBeNull();
    expect(attachmentFromPayload({ type: 'image', fileName: 'a.png', mimeType: 'image/png' })).toBeNull();
    expect(attachmentFromPayload({ type: 'file', fileName: 'a.txt' })).toBeNull();
  });
});
