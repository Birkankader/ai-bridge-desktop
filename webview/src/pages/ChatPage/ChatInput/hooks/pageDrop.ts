/**
 * Files dropped on a Windows window: the page hands them to the host for their paths.
 *
 * On Windows the window takes no drop of its own (Tauri's handler cannot work with today's
 * WebView2, see `desktop/src-tauri/src/native_drop.rs`), so WebView2 delivers the drop to the page
 * as HTML5 `drop`. A `File` here has no path, but WebView2 gives the host one: the files go out with
 * `chrome.webview.postMessageWithAdditionalObjects`, and the paths come back as
 * `NATIVE_DROP_ENTRIES`, the same push a drop on Linux or macOS makes. A folder goes as its
 * `FileSystemHandle`, which carries its path the same way.
 */

/** The key of the message; `DROP_MESSAGE_KEY` in `native_drop.rs` must be the same. */
export const DROP_MESSAGE_KEY = 'aiBridgeNativeDrop';

/**
 * The message, as text. It must be a string: Tauri's IPC handler sees every web message first and
 * stops WebView2 from passing anything else on to the app's handler (see `native_drop.rs`).
 */
export const DROP_MESSAGE = JSON.stringify({ [DROP_MESSAGE_KEY]: true });

/**
 * What Tauri's IPC handler says in the page's console when it fails to read the drop message as an
 * `invoke`: "JSON error: missing field `cmd` at line 1 column 27" (serde's error for an object
 * without `cmd`). Nothing failed; it is held back once.
 */
export const TAURI_REFUSAL = 'JSON error: missing field `cmd`';

/** How long after a drop Tauri's refusal is waited for. */
const REFUSAL_WAIT_MS = 3000;

/** Holds back the next console error that is Tauri's refusal of the drop message, and only that. */
function holdBackTauriRefusal(): void {
  const original = console.error;
  const restore = () => {
    if (console.error === quiet) console.error = original;
  };
  function quiet(...args: unknown[]) {
    if (typeof args[0] === 'string' && args[0].startsWith(TAURI_REFUSAL)) {
      restore();
      return;
    }
    original.apply(console, args);
  }
  console.error = quiet;
  setTimeout(restore, REFUSAL_WAIT_MS);
}

interface WebView2 {
  postMessageWithAdditionalObjects(message: unknown, additionalObjects: ArrayLike<unknown>): void;
}

/** WebView2's host object, when the page runs in WebView2 and it can hand over files. */
function webView2(): WebView2 | null {
  const host = (window as unknown as { chrome?: { webview?: Partial<WebView2> } }).chrome?.webview;
  return typeof host?.postMessageWithAdditionalObjects === 'function' ? (host as WebView2) : null;
}

/** Whether a drop's files can be handed to the host here (the desktop app on Windows). */
export function canHandOverDrops(): boolean {
  return webView2() !== null;
}

type DropItem = DataTransferItem & {
  getAsFileSystemHandle?: () => Promise<unknown>;
};

/**
 * Hands the dropped files that `keep` accepts, and every dropped folder, to the host. Must run while
 * the `drop` event is dispatched: the items are gone after it. Returns whether the host was there to
 * take them.
 */
export function handOverDrop(transfer: DataTransfer, keep: (file: File) => boolean): boolean {
  const host = webView2();
  if (!host) return false;
  const objects: Array<File | Promise<unknown>> = [];
  for (const item of Array.from(transfer.items) as DropItem[]) {
    if (item.kind !== 'file') continue;
    if (item.webkitGetAsEntry?.()?.isDirectory) {
      // A folder's `File` carries no path the host can read; its handle does.
      const handle = item.getAsFileSystemHandle?.();
      if (handle) objects.push(handle.catch(() => null));
      continue;
    }
    const file = item.getAsFile();
    if (file && keep(file)) objects.push(file);
  }
  if (objects.length === 0) return true;
  void Promise.all(objects).then((resolved) => {
    const handed = resolved.filter((object) => object != null);
    if (handed.length === 0) return;
    try {
      holdBackTauriRefusal();
      host.postMessageWithAdditionalObjects(DROP_MESSAGE, handed);
    } catch (error) {
      console.warn('[ChatInput] Could not hand the dropped files to the app', error);
    }
  });
  return true;
}

