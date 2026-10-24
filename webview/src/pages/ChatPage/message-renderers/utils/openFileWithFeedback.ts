import toast from 'react-hot-toast';
import { getAdapter } from '@/adapters';
import { i18n } from '@/i18n';

/**
 * Open a file in the host (the IDE's editor, or the browser host's equivalent)
 * and tell the user when that did not work.
 *
 * Shared by the tool renderers whose rows are clickable paths. A click on a
 * path that cannot be opened used to do nothing at all -- the adapter's promise
 * rejected with no one listening. Same behaviour as `MarkdownFileLink`, which
 * keeps its own copy because it also resolves the link first.
 *
 * Fire-and-forget by design: a click handler has nothing to await.
 */
export function openFileWithFeedback(path: string, line?: number, column?: number): void {
  // Trailing positions that were not given are not passed on, so the adapter sees
  // the same call the renderers made before this existed: `openFile(path)`.
  const args: [string, number?, number?] =
    column !== undefined ? [path, line, column] : line !== undefined ? [path, line] : [path];
  getAdapter()
    .openFile(...args)
    .catch((error: unknown) => {
      console.error('[openFile] Failed to open', path, error);
      toast.error(i18n.t('chat:fileOpenFailed', { path }));
    });
}
