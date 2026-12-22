import { createContext, useContext, useMemo, useState, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { isRemotePage } from '@/config/environment';
import { useTranslation } from '@/i18n';
import { Route, pathToRoute } from '@/router/routes';
import { useMusicClock, useMusicSound, useMusicTurn, type MusicSound } from './music';
import { clockOffsetOf, readViewMusic, type OfficeView } from './officeTypes';
import { playingAt, songOf, waitingAt, type MusicBox, type Play, type Song } from './room/music';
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
  const [trouble, setTrouble] = useState<{ play: number; what: SongTrouble } | null>(null);
  const [stalled, setStalled] = useState<number | null>(null);
  const [starts, setStarts] = useState(0);
  const play = playingAt(box.plays, at);
  const song = play ? songOf(box, play) : null;
  const now = play && song ? { play, song } : null;
  const wanted = now !== null && !sound.muted && (onOfficePage || !isRemotePage());
  const turn = useMusicTurn(wanted);
  const failed = now && trouble?.play === now.play.id ? trouble.what : null;
  const plays = wanted && turn && !failed;
  const music: OfficeMusic = {
    now,
    waiting: waitingAt(box.plays, at).length,
    sound,
    setSound,
    elsewhere: wanted && !turn,
    trouble: failed,
    stalled: plays && stalled === now?.play.id,
    start: () => setStarts(count => count + 1),
    by: now && now.play.by !== view?.me.id ? nameOf(view, now.play.by) : null,
  };
  return (
    <OfficeMusicContext.Provider value={music}>
      {children}
      {now && plays && (
        <SongFrame
          key={now.play.id}
          play={now.play}
          song={now.song}
          offset={offset}
          volume={sound.volume}
          title={t('music.playerLabel', { title: now.song.title, artist: now.song.artist })}
          starts={starts}
          onStalled={waits => setStalled(waits ? now.play.id : null)}
          onTrouble={what => setTrouble({ play: now.play.id, what })}
        />
      )}
    </OfficeMusicContext.Provider>
  );
}
