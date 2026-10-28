import { useEffect } from 'react';

/**
 * Sets `document.title` to a fixed string for pages that have a stable label
 * (e.g. Settings), as opposed to the session-driven `useDocumentTitle`.
 *
 * The window title is the WebView's document.title. A page that never sets one leaves
 * the window with no title (or the raw URL); setting one here names the window.
 *
 * An empty title is ignored so we never clobber an existing label with a blank.
 */
export function useStaticDocumentTitle(title: string) {
  useEffect(() => {
    if (title) {
      document.title = title;
    }
  }, [title]);
}
