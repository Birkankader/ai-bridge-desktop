import { useSyncExternalStore } from 'react';
import toast from 'react-hot-toast';
import { MessageType, type CanvasDocument } from '@/shared';
import { quoteForReply } from '../ChatInput/composerEvents';
import { setPanelOpen } from './panelState';
import type { useBridge } from '@/hooks/useBridge';

/**
 * Which canvas document the Canvas tab should show next: the one the agent just wrote. A small
 * external store, because the watcher that hears the agent is drawn by the chat page while the tab
 * is drawn only once the side dock has been opened.
 */
let focus: { sessionId: string; canvasId: string; key: number } | null = null;
const listeners = new Set<() => void>();

export function focusCanvas(sessionId: string, canvasId: string): void {
  focus = { sessionId, canvasId, key: (focus?.key ?? 0) + 1 };
  for (const listener of listeners) listener();
}

export function useCanvasFocus(): typeof focus {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => focus,
  );
}

/** Show one document in the Canvas tab, opening the tab: a card in the conversation was clicked. */
export function openCanvasDocument(sessionId: string, canvasId: string): void {
  focusCanvas(sessionId, canvasId);
  setPanelOpen('canvas', true);
}

type Send = ReturnType<typeof useBridge>['send'];

/**
 * Show an HTML document as a page in the user's browser, where its scripts run. The core writes it
 * to a file of its own and hands that to the OS; a failure, a paired device's refusal included, is
 * said in a toast.
 */
export async function openCanvasInBrowser(send: Send, request: { workingDir: string; sessionId: string; id: string }): Promise<void> {
  try {
    await send(MessageType.OPEN_CANVAS_IN_BROWSER, request);
  } catch (reason) {
    toast.error(reason instanceof Error ? reason.message : String(reason));
  }
}

/** For tests. */
export function resetCanvasFocus(): void {
  focus = null;
}

/**
 * Part of a canvas document as the composer shows it: which document and version it is from, so
 * the agent can find it with `canvas_read`, then the text as a quote to write under. One fixed
 * English form whatever the language of the UI, like a quoted file.
 */
export function canvasSelectionForComposer(document: Pick<CanvasDocument, 'id' | 'title' | 'version'>, text: string): string {
  return `On the canvas, document "${document.title}" (id ${document.id}, version ${document.version}), this part:\n${quoteForReply(text)}`;
}

/** A code document as Markdown, in a fence longer than any run of backticks in it. */
export function codeAsMarkdown(content: string, language: string | undefined): string {
  const longest = (content.match(/`+/g) ?? []).reduce((most, run) => Math.max(most, run.length), 0);
  const marks = '`'.repeat(Math.max(3, longest + 1));
  return `${marks}${language ?? ''}\n${content}\n${marks}`;
}
