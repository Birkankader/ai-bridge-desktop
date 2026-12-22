import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/Button';
import { useTranslation } from '@/i18n';
import { positionAt, type Play, type Song } from './room/music';

/** YouTube's player without cookies until it plays: the one address the app's policy lets a frame show. */
export const YOUTUBE = 'https://www.youtube-nocookie.com';

/** How far this computer may be from the rest of the office before the song is moved, in seconds. */
const DRIFT = 3;
/** How long after a move the player has to load before it is moved again, in milliseconds. */
const SETTLE = 10_000;
/** How long the player has to say anything before it counts as unreachable, in milliseconds. */
const PATIENCE = 15_000;
/** The player's own words for a video that waits to be started, one that plays and one that is paused. */
const UNSTARTED = -1;
const PLAYING = 1;
const PAUSED = 2;
const CUED = 5;
/** How long a video may wait or be paused before the user is offered to start it, in milliseconds. */
const STALLED = 4_000;

/** Why a song cannot be heard here: the video is not allowed or gone, or YouTube did not answer. */
export type SongTrouble = 'refused' | 'unreachable';

/** The player's address for a video from `start` seconds on. `video` was checked when it was read. */
export function playerAddress(video: string, start: number, origin: string): string {
  const query = new URLSearchParams({
    enablejsapi: '1', autoplay: '1', playsinline: '1', rel: '0', start: String(Math.floor(start)), origin,
  });
  return `${YOUTUBE}/embed/${encodeURIComponent(video)}?${query.toString()}`;
}

/** What the player said that matters here; null for anything else, and for what is not JSON. */
export function readPlayerMessage(data: unknown): { state?: number; time?: number; failed?: true } | null {
  if (typeof data !== 'string') return null;
  try {
    const message = JSON.parse(data) as { event?: unknown; info?: unknown } | null;
    if (!message || typeof message !== 'object') return null;
    if (message.event === 'onError') return { failed: true };
    if (!message.info || typeof message.info !== 'object') return {};
    const { playerState, currentTime } = message.info as Record<string, unknown>;
    return {
      ...(typeof playerState === 'number' ? { state: playerState } : {}),
      ...(typeof currentTime === 'number' ? { time: currentTime } : {}),
    };
  } catch {
    return null;
  }
}

interface Props {
  play: Play;
  song: Song;
  /** How far the office server's clock is ahead of this computer's, in milliseconds. */
  offset: number;
  /** 0 to 100. */
  volume: number;
  title: string;
  onTrouble: (trouble: SongTrouble) => void;
}

/**
 * One song in YouTube's own player, started where the office is in it and kept there. Only its sound is
 * wanted: the player stands in the window, unseen and out of the way of the pointer and the Tab key. A
 * browser that starts no sound by itself, or a media key that paused it, leaves a button to start it. The
 * page loads no script of YouTube's: it talks to the frame with `postMessage` and listens only to that
 * frame. Mount it with the play's id as its key; the address is made once, so turning the volume never
 * loads it again.
 */
export function SongFrame({ play, song, offset, volume, title, onTrouble }: Props) {
  const { t } = useTranslation('office');
  const frame = useRef<HTMLIFrameElement>(null);
  const [src] = useState(() => playerAddress(song.video, positionAt(play, Date.now() + offset), window.location.origin));
  const latest = useRef({ play, offset, volume, onTrouble });
  const answered = useRef(false);
  const [stalled, setStalled] = useState(false);

  const command = (func: string, ...args: unknown[]) => {
    frame.current?.contentWindow?.postMessage(JSON.stringify({ event: 'command', func, args }), YOUTUBE);
  };

  useEffect(() => {
    latest.current = { play, offset, volume, onTrouble };
  });
  useEffect(() => {
    if (answered.current) command('setVolume', volume);
  }, [volume]);

  useEffect(() => {
    let movedAt = Date.now();
    let playing = false;
    let stall: number | undefined;
    // The player tells its state only to a page that asked; it may not be there yet, so ask again.
    const listen = () => frame.current?.contentWindow?.postMessage(
      JSON.stringify({ event: 'listening', id: 1, channel: 'widget' }), YOUTUBE,
    );
    const asking = window.setInterval(listen, 250);
    const patience = window.setTimeout(() => {
      window.clearInterval(asking);
      if (!answered.current) latest.current.onTrouble('unreachable');
    }, PATIENCE);
    const heard = (event: MessageEvent) => {
      if (event.origin !== YOUTUBE || event.source !== frame.current?.contentWindow) return;
      const message = readPlayerMessage(event.data);
      if (!message) return;
      if (message.failed) {
        latest.current.onTrouble('refused');
        return;
      }
      if (!answered.current) {
        answered.current = true;
        window.clearInterval(asking);
        window.clearTimeout(patience);
        command('setVolume', latest.current.volume);
      }
      if (message.state !== undefined) {
        playing = message.state === PLAYING;
        const waits = [UNSTARTED, PAUSED, CUED].includes(message.state);
        if (!waits) {
          window.clearTimeout(stall);
          stall = undefined;
          setStalled(false);
        } else {
          stall ??= window.setTimeout(() => setStalled(true), STALLED);
        }
      }
      // Behind or ahead of the office (a slow start, an advertisement): back to where it is.
      if (message.time === undefined || !playing) return;
      const now = Date.now();
      const position = positionAt(latest.current.play, now + latest.current.offset);
      if (Math.abs(message.time - position) > DRIFT && now - movedAt > SETTLE) {
        movedAt = now;
        command('seekTo', position, true);
      }
    };
    window.addEventListener('message', heard);
    return () => {
      window.removeEventListener('message', heard);
      window.clearInterval(asking);
      window.clearTimeout(patience);
      window.clearTimeout(stall);
    };
  }, []);

  const start = () => {
    command('seekTo', positionAt(play, Date.now() + offset), true);
    command('playVideo');
  };

  return (
    <>
      <iframe
        ref={frame}
        src={src}
        title={title}
        allow="autoplay; encrypted-media"
        referrerPolicy="strict-origin-when-cross-origin"
        aria-hidden="true"
        tabIndex={-1}
        // Inside the window and with a size, only see-through: a browser slows down a frame it does not draw.
        className="pointer-events-none fixed bottom-0 right-0 -z-10 h-[200px] w-[200px] border-0 opacity-0"
      />
      {stalled && (
        <div role="status" className="flex items-center gap-2 text-xs text-text-secondary">
          <span className="min-w-0 flex-1">{t('music.stalled')}</span>
          <Button variant="line" size="sm" onClick={start}>{t('music.start')}</Button>
        </div>
      )}
    </>
  );
}
