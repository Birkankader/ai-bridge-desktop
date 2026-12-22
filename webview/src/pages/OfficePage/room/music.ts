/**
 * The office's music box as the office server sends it: the songs in it, the user's coins, and the
 * songs people put on, one after another on the server's clock. The server plays nothing and needs no
 * internet; a song is a YouTube video's id, which every computer in the office plays for itself
 * ({@link ../MusicPlayer}). Pure, so it is tested without a player or a room.
 */

/** A song in the box. */
export interface Song {
  /** The server's id for it, such as `take.on.me`. */
  id: string;
  title: string;
  artist: string;
  /** The YouTube video's id, never an address. */
  video: string;
  /** How long it lasts. */
  seconds: number;
}

/** A song someone put on for a coin. */
export interface Play {
  id: number;
  /** The {@link Song.id}. */
  song: string;
  /** The person who put it on. */
  by: string;
  /** When it starts, in milliseconds on the server's clock. */
  start: number;
  seconds: number;
}

export interface MusicBox {
  /** Tokens for one coin; one coin plays one song. */
  coinPrice: number;
  /** Tokens for one coin without a campaign; only while a campaign makes it cheaper. */
  coinWas?: number;
  /** The user's own coins. */
  coins: number;
  songs: Song[];
  /** The song that plays and the ones waiting, in the order they play. */
  plays: Play[];
}

/** What a YouTube video id looks like: the only thing of the server's that goes into the player's address. */
const VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;

function isCount(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0;
}

function readSong(value: unknown): Song[] {
  if (!value || typeof value !== 'object') return [];
  const { id, title, artist, video, seconds } = value as Record<string, unknown>;
  if (typeof id !== 'string' || id === '' || typeof title !== 'string' || typeof artist !== 'string') return [];
  if (typeof video !== 'string' || !VIDEO_ID.test(video) || !isCount(seconds) || seconds === 0) return [];
  return [{ id, title, artist, video, seconds }];
}

function readPlay(value: unknown, songs: readonly Song[]): Play[] {
  if (!value || typeof value !== 'object') return [];
  const { id, song, by, start, seconds } = value as Record<string, unknown>;
  if (!isCount(id) || typeof song !== 'string' || typeof by !== 'string' || !isCount(start) || !isCount(seconds)) return [];
  if (!songs.some(known => known.id === song)) return [];
  return [{ id, song, by, start, seconds }];
}

/** The view's music box; null from an office server without one, or with it turned off. */
export function readMusic(value: unknown): MusicBox | null {
  if (!value || typeof value !== 'object') return null;
  const { coinPrice, coinWas, coins, songs, plays } = value as Record<string, unknown>;
  if (!isCount(coinPrice) || !isCount(coins) || !Array.isArray(songs)) return null;
  const known = songs.flatMap(readSong);
  const read = Array.isArray(plays) ? plays.flatMap(play => readPlay(play, known)) : [];
  return {
    coinPrice,
    ...(isCount(coinWas) && coinWas > coinPrice ? { coinWas } : {}),
    coins,
    songs: known,
    plays: read.sort((a, b) => a.start - b.start),
  };
}

/** When a play is over, in milliseconds on the server's clock. */
export function playEnd(play: Play): number {
  return play.start + play.seconds * 1000;
}

/** The song that plays at `now` (the server's clock, in milliseconds), if one does. */
export function playingAt(plays: readonly Play[], now: number): Play | null {
  return plays.find(play => play.start <= now && now < playEnd(play)) ?? null;
}

/** The songs still to come at `now`, the next one first. */
export function waitingAt(plays: readonly Play[], now: number): Play[] {
  return plays.filter(play => play.start > now);
}

/** How long before a song starts its player is opened, so it is ready to play on time, in milliseconds. */
export const READY = 8_000;

/** The song whose player is to be made ready at `now`: the next one, once it is near. */
export function readyingAt(plays: readonly Play[], now: number): Play | null {
  return plays.find(play => play.start > now && play.start - READY <= now) ?? null;
}

/** Milliseconds from `now` until a song next is made ready, starts or ends; null when nothing is left to play. */
export function untilChange(plays: readonly Play[], now: number): number | null {
  const next = plays.flatMap(play => [play.start - READY, play.start, playEnd(play)]).filter(at => at > now);
  return next.length === 0 ? null : Math.min(...next) - now;
}

/** How far into the song everyone is at `now`, in seconds. */
export function positionAt(play: Play, now: number): number {
  return Math.min(play.seconds, Math.max(0, (now - play.start) / 1000));
}

export function songOf(box: MusicBox, play: Play): Song | null {
  return box.songs.find(song => song.id === play.song) ?? null;
}

/** A song's length as a clock shows it: `3:47`. */
export function songLength(seconds: number): string {
  return `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;
}
