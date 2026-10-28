import { api } from '@/api/ClaudeCodeApi';
import { getBridge } from '@/api/bridge/Bridge';
import { parseSessionIdFromPath } from '@/router';
import { MessageType } from '@/shared';
import { NOTIFICATION_TEMPLATES } from './templates';
import {
  NotificationKind,
  SOUND_OFF,
  type NotificationContext,
  type SoundSelection,
} from './types';

/**
 * Emits an operating-system notification for the given event kind.
 *
 * The webview never constructs a `Notification` itself: the desktop host draws the operating
 * system's own notification (and flags the taskbar), so the webview only asks for it with
 * SHOW_NOTIFICATION. There is no permission to wait for. Callers can invoke it unconditionally.
 *
 * Sound playback is delegated to the host via `PLAY_SYSTEM_SOUND` so a specific OS sound plays
 * consistently. When `soundSelection !== SOUND_OFF`, the selected `soundId` is sent to the host in
 * fire-and-forget fashion.
 */
export function notify(
  kind: NotificationKind,
  ctx: NotificationContext,
  soundSelection: SoundSelection,
): void {
  if (typeof window === 'undefined') return;

  const template = NOTIFICATION_TEMPLATES[kind];
  notifyDesktop(template.title(ctx), template.body(), ctx, soundSelection);
}

function playSound(soundSelection: SoundSelection): void {
  if (soundSelection === SOUND_OFF) return;
  api.sounds.play(soundSelection).catch((err: unknown) => {
    // Sound playback is best-effort; do not propagate failure to the caller.
    console.warn('[notify] PLAY_SYSTEM_SOUND failed:', err);
  });
}

/**
 * Ask the desktop host for an operating-system notification. Fire-and-forget: the host does not
 * answer, and a notification that cannot be sent is not worth failing the caller for.
 *
 * `sessionId` is the conversation the notification is about, so the host can bring that window
 * forward when it is clicked. The caller's context names it when it knows; otherwise it is read
 * off the route this window is showing.
 */
function notifyDesktop(
  title: string,
  body: string,
  ctx: NotificationContext,
  soundSelection: SoundSelection,
): void {
  const sessionId = ctx.sessionId ?? parseSessionIdFromPath(window.location.pathname);
  getBridge().sendRaw({
    type: MessageType.SHOW_NOTIFICATION,
    payload: { title, body, ...(sessionId ? { sessionId } : {}) },
    timestamp: Date.now(),
  });
  playSound(soundSelection);
}
