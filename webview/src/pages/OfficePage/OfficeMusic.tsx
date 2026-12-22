import { createContext, useContext, useMemo, useState, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { Route, pathToRoute } from '@/router/routes';
import { useMusicClock, useMusicSound, useMusicTurn, type MusicSound } from './music';
import { clockOffsetOf, readViewMusic, type OfficeView } from './officeTypes';
import { playingAt, readyingAt, songOf, waitingAt, type MusicBox, type Play, type Song } from './room/music';
import { SongFrame, type SongTrouble } from './SongFrame';
import { useOffice } from './useOffice';

/** What the office's music box plays, and this computer's own say in it. */
export interface OfficeMusic {
  /** The song everyone hears now; null while the box is quiet. */
  now: { play: Play; song: Song } | null;
  /** How many songs wait after it. */
  waiting: number;
  sound: MusicSound;
  setSound: (change: Partial<MusicSound>) => void;
  /** Another window of the app plays it. */
  elsewhere: boolean;
  /** Why the song cannot be heard here. */
  trouble: SongTrouble | null;
  /** The player waits to be started; `start` does it. */
  stalled: boolean;
  start: () => void;
  /** The name the office shows for who put the song on; null for the user themself. */
  by: string | null;
}

const SILENT: MusicBox = { coinPrice: 0, coins: 0, songs: [], plays: [] };
const QUIET: OfficeMusic = {
  now: null, waiting: 0, sound: { volume: 0, muted: true }, setSound: () => undefined,
  elsewhere: false, trouble: null, stalled: false, start: () => undefined, by: null,
};
const OfficeMusicContext = createContext<OfficeMusic>(QUIET);

/** The office's music as {@link OfficeMusicProvider} plays it; quiet outside of it. */
export function useOfficeMusic(): OfficeMusic {
  return useContext(OfficeMusicContext);
}

function nameOf(view: OfficeView | null, id: string): string {
  return view?.people.find(person => person.id === id)?.name || id;
}

/**
 * Plays the office's music for the whole app, on whichever page the user is, so a song goes on from page
 * to page: it stands over every page of the shell, and the Office page's card (`MusicPlayer`) and the
 * rail's (`RailMusic`) only show it and turn it down. One window of the app plays at a time. On a paired
 * device it plays only while its Office page is open: the computer beside it plays already.
 */
export function OfficeMusicProvider({ children }: { children: ReactNode }) {
  const { t } = useTranslation('office');
  const { view } = useOffice();
  const onOfficePage = pathToRoute(useLocation().pathname) === Route.OFFICE;
  // A new object only when a song or a coin came or went.
  const key = JSON.stringify(readViewMusic(view));
  const box = useMemo(() => readViewMusic(view) ?? SILENT, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  const offset = clockOffsetOf(view);
  const at = useMusicClock(box.plays, offset);
  const [sound, setSound] = useMusicSound();
  const [troubles, setTroubles] = useState<Record<number, SongTrouble>>({});
  const [stalled, setStalled] = useState<number | null>(null);
  const [starts, setStarts] = useState(0);
  const play = playingAt(box.plays, at);
  const song = play ? songOf(box, play) : null;
  const now = play && song ? { play, song } : null;
  // The next song's player opens a little early and waits, so the song starts with everyone else's.
  const next = readyingAt(box.plays, at);
  const nextSong = next ? songOf(box, next) : null;
  const open = [...(now ? [now] : []), ...(next && nextSong ? [{ play: next, song: nextSong }] : [])];
  const wanted = open.length > 0 && !sound.muted && (onOfficePage || !isRemotePage());
  const turn = useMusicTurn(wanted);
  const failed = now ? troubles[now.play.id] ?? null : null;
  const plays = wanted && turn;
  const music: OfficeMusic = {
    now,
    waiting: waitingAt(box.plays, at).length,
    sound,
    setSound,
    elsewhere: wanted && !turn,
    trouble: failed,
    stalled: plays && !failed && stalled === now?.play.id,
    start: () => setStarts(count => count + 1),
    by: now && now.play.by !== view?.me.id ? nameOf(view, now.play.by) : null,
  };
  return (
    <OfficeMusicContext.Provider value={music}>
      {children}
      {plays && open.filter(({ play: { id } }) => !troubles[id]).map(({ play: one, song: its }) => (
        <SongFrame
          key={one.id}
          play={one}
          song={its}
          offset={offset}
          volume={sound.volume}
          title={t('music.playerLabel', { title: its.title, artist: its.artist })}
          starts={starts}
          onStalled={waits => setStalled(waits ? one.id : null)}
          onTrouble={what => setTroubles(known => ({ ...known, [one.id]: what }))}
        />
      ))}
    </OfficeMusicContext.Provider>
  );
}
