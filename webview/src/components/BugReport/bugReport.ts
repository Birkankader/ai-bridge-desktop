/**
 * The bug report form's small parts that are not drawing: the event that opens it, the files it
 * attaches, and the answer of `SEND_BUG_REPORT`.
 */

/** Dispatched on `window` to open the form; the shell's `BugReportHost` listens. */
export const OPEN_BUG_REPORT_EVENT = 'aibridge:open-bug-report';

/** Open the bug report form, from anywhere (the rail's button, the command palette). */
export function openBugReport(): void {
  window.dispatchEvent(new Event(OPEN_BUG_REPORT_EVENT));
}

/** The core's limits (`bug_report` in the core), checked here first so the form can say so. */
export const MAX_TITLE_CHARS = 200;
export const MAX_TEXT_CHARS = 20_000;
export const MAX_FILES = 5;
export const MAX_FILE_BYTES = 10 * 1024 * 1024;

export interface BugReportFile {
  /** A key for the list on screen. */
  id: string;
  name: string;
  type: string;
  size: number;
  /** The file's bytes in base64, as the core reads them. */
  data: string;
}

let nextFileId = 0;

/** A file as the form sends it: its bytes in base64, read once when it is added. */
export function readFile(file: File): Promise<BugReportFile> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('read failed'));
    reader.onload = () => {
      const url = String(reader.result ?? '');
      const comma = url.indexOf(',');
      nextFileId += 1;
      resolve({
        id: `file-${nextFileId}`,
        name: file.name || 'attachment',
        type: file.type || 'application/octet-stream',
        size: file.size,
        data: comma >= 0 ? url.slice(comma + 1) : '',
      });
    };
    reader.readAsDataURL(file);
  });
}

/** `12 KB`, `3.4 MB`: a size as a person reads it. */
export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** Why the core did not send a report: the reasons the form has words for. */
export type BugReportFailure = 'invalid' | 'tooLarge' | 'unsupported' | 'noOutlook' | 'outlook' | 'noBrowser';

/**
 * Where this build's reports go: by mail to the address it was made with, or, in a build with none
 * (every published release), to an issue on GitHub that opens filled in in the user's browser.
 */
export type BugReportTarget = 'mail' | 'issue';

/**
 * The core's answer. For a mail, `to` is where the report went (the core holds the one recipient)
 * and `queued` means it still waits in the Outbox of an Outlook that was not running, and goes when
 * Outlook next runs. For an issue, `text` is the whole report when it was too long for the page.
 */
export type BugReportAnswer =
  | { status: 'ok'; target: 'mail'; to: string; queued?: boolean }
  | { status: 'ok'; target: 'issue'; text: string | null }
  | { status: 'error'; reason: BugReportFailure; detail?: string };

/** The chat the window shows, from its path (`/sessions/<id>`); none for a new chat or a page. */
export function sessionIdOf(pathname: string): string | undefined {
  const match = /\/sessions\/([^/?#]+)/.exec(pathname);
  return match && match[1] !== 'new' ? decodeURIComponent(match[1]) : undefined;
}
