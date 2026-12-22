import { describe, expect, it } from 'vitest';
import BOOK from '../../../../../desktop/crates/ai-bridge-office-server/src/songs.json';
import { DEFAULT_SOUND, MUSIC_KEY, readMusicSound, writeMusicSound } from '../music';
import { layoutFor } from '../room/layout';
import { playingAt, positionAt, readMusic, readyingAt, songLength, songOf, untilChange, waitingAt, type Play } from '../room/music';
import { FIGURE_RADIUS, floorPlan, isClear, jukeboxSpot } from '../room/wander';
import { playerAddress, readPlayerMessage } from '../SongFrame';

const [first, second] = BOOK.songs;
const play = (id: number, song: string, start: number, seconds = 100): Play => ({ id, song, by: 'a', start, seconds });

describe('readMusic', () => {
  it('reads every song the office server is built with', () => {
    const box = readMusic({ coinPrice: BOOK.coinPrice, coins: 2, songs: BOOK.songs, plays: [] });
    expect(box?.songs).toEqual(BOOK.songs);
    expect(box).toMatchObject({ coinPrice: BOOK.coinPrice, coins: 2, plays: [] });
  });

  it('is null without a box', () => {
    expect(readMusic(null)).toBeNull();
    expect(readMusic(undefined)).toBeNull();
    expect(readMusic({ songs: BOOK.songs })).toBeNull();
  });

  it('leaves out a song whose video is not an id, and plays of songs it does not know', () => {
    const bad = { id: 'bad', title: 'Bad', artist: 'B', video: 'x/../../evil', seconds: 10 };
    const box = readMusic({
      coinPrice: 1, coins: 0, songs: [bad, first],
      plays: [play(1, 'bad', 0), play(3, first.id, 500), play(2, first.id, 100)],
    });
    expect(box?.songs.map(song => song.id)).toEqual([first.id]);
    expect(box?.plays.map(kept => kept.id)).toEqual([2, 3]);
  });
});

describe('what plays', () => {
  const plays = [play(1, first.id, 1_000), play(2, second.id, 104_000)];

  it('goes from one song to the next on the server\'s clock', () => {
    expect(playingAt(plays, 999)).toBeNull();
    expect(playingAt(plays, 1_000)?.id).toBe(1);
    expect(playingAt(plays, 100_999)?.id).toBe(1);
    expect(playingAt(plays, 101_000)).toBeNull();
    expect(playingAt(plays, 104_000)?.id).toBe(2);
    expect(waitingAt(plays, 1_000).map(kept => kept.id)).toEqual([2]);
  });

  it('knows when it next changes', () => {
    expect(untilChange(plays, 0)).toBe(1_000);
    expect(untilChange(plays, 1_000)).toBe(95_000);
    expect(untilChange(plays, 96_000)).toBe(5_000);
    expect(untilChange(plays, 101_000)).toBe(3_000);
    expect(untilChange(plays, 204_000)).toBeNull();
  });

  it('makes the next song ready a little before it starts', () => {
    expect(readyingAt(plays, 95_999)).toBeNull();
    expect(readyingAt(plays, 96_000)?.id).toBe(2);
    expect(readyingAt(plays, 103_999)?.id).toBe(2);
    expect(readyingAt(plays, 104_000)).toBeNull();
  });

  it('knows how far into a song the office is', () => {
    expect(positionAt(plays[0], 0)).toBe(0);
    expect(positionAt(plays[0], 31_500)).toBe(30.5);
    expect(positionAt(plays[0], 999_999)).toBe(100);
    expect(songLength(227)).toBe('3:47');
    expect(songLength(60)).toBe('1:00');
  });

  it('names the song of a play', () => {
    const box = readMusic({ coinPrice: 1, coins: 0, songs: BOOK.songs, plays });
    expect(box && songOf(box, plays[1])?.id).toBe(second.id);
  });
});

describe('this computer\'s volume', () => {
  const storage = (value: string | null) => ({ getItem: (key: string) => (key === MUSIC_KEY ? value : null) });

  it('is kept, and what cannot be read is the default', () => {
    const kept = new Map<string, string>();
    writeMusicSound({ volume: 15, muted: true }, { setItem: (key, value) => void kept.set(key, value) });
    expect(readMusicSound(storage(kept.get(MUSIC_KEY) ?? null))).toEqual({ volume: 15, muted: true });
    expect(readMusicSound(storage(null))).toEqual(DEFAULT_SOUND);
    expect(readMusicSound(storage('{nope'))).toEqual(DEFAULT_SOUND);
    expect(readMusicSound(storage('{"volume":500}'))).toEqual({ volume: 100, muted: false });
  });
});

describe('the player', () => {
  it('is asked for from the moment the office is at', () => {
    const address = new URL(playerAddress('djV11Xbc914', 42.9, 'http://tauri.localhost'));
    expect(address.origin + address.pathname).toBe('https://www.youtube-nocookie.com/embed/djV11Xbc914');
    expect(Object.fromEntries(address.searchParams)).toMatchObject({
      enablejsapi: '1', autoplay: '1', start: '42', origin: 'http://tauri.localhost',
    });
  });

  it('says where it is and when it cannot play', () => {
    expect(readPlayerMessage('{"event":"infoDelivery","info":{"playerState":1,"currentTime":12.5}}')).toEqual({ state: 1, time: 12.5 });
    expect(readPlayerMessage('{"event":"onError","info":150}')).toEqual({ failed: true });
    expect(readPlayerMessage('{"event":"onReady"}')).toEqual({});
    expect(readPlayerMessage('nope')).toBeNull();
    expect(readPlayerMessage({ event: 'onError' })).toBeNull();
  });
});

describe('the box in the room', () => {
  it('stands inside the walls, clear of the shelf, the cooler, the plants and the walkway', () => {
    for (const people of [0, 1, 4, 5, 8, 9, 16, 30]) {
      const layout = layoutFor(people);
      const { minX, maxX, minZ, maxZ } = layout.bounds;
      const floor = { minX: minX - 1.6, maxX: maxX + 1.6, minZ: minZ - 1.7, maxZ: maxZ + 1.1 };
      const plan = floorPlan(layout, floor, true);
      const without = floorPlan(layout, floor);
      const spot = jukeboxSpot(floor);
      expect(spot.z - 0.41, `${people} people`).toBeGreaterThan(plan.shelf.maxZ);
      expect(spot.z + 0.41, `${people} people`).toBeLessThan(floor.maxZ);
      for (const round of without.rounds) {
        expect(Math.hypot(round.x - spot.x, round.z - spot.z), `${people} people`).toBeGreaterThan(round.r + 0.4);
      }
      expect(isClear(plan, spot)).toBe(false);
      expect(isClear(plan, { x: plan.left, z: spot.z }, FIGURE_RADIUS), `${people} people`).toBe(true);
    }
  });
});
