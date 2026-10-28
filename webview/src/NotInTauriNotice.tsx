/**
 * What a page opened outside the desktop app shows (a plain browser tab on the Vite dev server, or on
 * the built files): one static message, instead of trying to reach a host that is not there.
 *
 * Static on purpose, and not translated: nothing is loaded for it (no catalog, no bridge), and
 * whoever sees it is looking at the wrong window rather than at the app.
 */
export const NOT_IN_TAURI_TITLE = 'AI Bridge runs as a desktop app';
export const NOT_IN_TAURI_DETAIL = 'This page is the app’s interface and cannot run in a web browser. Open AI Bridge from its own window.';

export function NotInTauriNotice() {
  return (
    <div
      role="alert"
      className="fixed inset-0 flex flex-col items-center justify-center gap-2 p-6 bg-surface-base text-center"
    >
      <h1 className="text-lg font-semibold text-text-primary">{NOT_IN_TAURI_TITLE}</h1>
      <p className="max-w-sm text-sm text-text-secondary">{NOT_IN_TAURI_DETAIL}</p>
    </div>
  );
}
