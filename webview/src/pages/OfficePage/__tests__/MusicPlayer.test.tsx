import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const openUrl = vi.fn(async () => undefined);
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openUrl }) }));
let view: unknown = null;
vi.mock('../useOffice', () => ({ useOffice: () => ({ view }) }));
const remote = vi.hoisted(() => ({ page: false }));
vi.mock('@/config/environment', async original => ({
  ...await original<typeof import('@/config/environment')>(), isRemotePage: () => remote.page,
}));

import { MemoryRouter, useNavigate } from 'react-router-dom';
import { RailMusic } from '@/components/AppShell/RailMusic';

import { MUSIC_KEY } from '../music';
import { MusicDialog } from '../MusicDialog';
import { MusicPlayer } from '../MusicPlayer';
import { OfficeMusicProvider } from '../OfficeMusic';
import { roomMenuEntries, type MusicMenu } from '../RoomMenu';
import type { MusicBox, Song } from '../room/music';
import { YOUTUBE } from '../SongFrame';

const NOW = 1_800_000_000_000;
const SONGS: Song[] = [
  { id: 'one', title: 'First', artist: 'Anna', video: 'aaaaaaaaaaa', seconds: 200 },
  { id: 'two', title: 'Second', artist: 'Bora', video: 'bbbbbbbbbbb', seconds: 100 },
];
const PLAYS = [{ id: 7, song: 'one', by: 'ayse', start: NOW - 30_000, seconds: 200 }];
const box = (change: Partial<MusicBox> = {}): MusicBox => ({ coinPrice: 2_000_000, coins: 1, songs: SONGS, plays: PLAYS, ...change });
const nameOf = (id: string) => (id === 'ayse' ? 'Ayşe' : id);
const player = () => document.querySelector('iframe');

beforeEach(() => {
  localStorage.clear();
  remote.page = false;
  openUrl.mockClear();
  vi.useFakeTimers({ now: NOW, toFake: ['Date', 'setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
});
afterEach(() => { vi.useRealTimers(); });

const officeView = (change: Partial<MusicBox> = {}) => ({
  enabled: true, me: { id: 'me', name: 'Deniz', state: 'idle' }, status: { phase: 'connected' },
  people: [{ id: 'ayse', name: 'Ayşe', state: 'idle' }], clockOffset: 0, music: box(change),
});

function showPlayer(change: Partial<MusicBox> = {}, idle = true) {
  const onChoose = vi.fn();
  view = officeView(change);
  const shown = render(
    <MemoryRouter initialEntries={['/office']}>
      <OfficeMusicProvider><MusicPlayer idle={idle} onChoose={onChoose} /></OfficeMusicProvider>
    </MemoryRouter>,
  );
  return { ...shown, onChoose };
}

/** What YouTube's player tells the page. */
function says(message: unknown, origin = YOUTUBE) {
  act(() => {
    window.dispatchEvent(new MessageEvent('message', { data: JSON.stringify(message), origin, source: player()?.contentWindow }));
  });
}

describe('MusicPlayer', () => {
  it('plays the song everyone hears, from where the office is in it', () => {
    showPlayer();
    expect(screen.getByText('First')).toBeInTheDocument();
    expect(screen.getByText(/Ayşe/)).toBeInTheDocument();
    const src = new URL(player()?.src ?? '');
    expect(src.pathname).toBe('/embed/aaaaaaaaaaa');
    expect(src.searchParams.get('start')).toBe('30');
  });

  it('turns only its own volume, without loading the song again', () => {
    showPlayer();
    const frame = player();
    const post = vi.spyOn(frame!.contentWindow!, 'postMessage');
    says({ event: 'initialDelivery', info: { playerState: 1, currentTime: 30 } });
    expect(post).toHaveBeenCalledWith(JSON.stringify({ event: 'command', func: 'setVolume', args: [40] }), YOUTUBE);
    fireEvent.change(screen.getByRole('slider'), { target: { value: '15' } });
    expect(post).toHaveBeenLastCalledWith(JSON.stringify({ event: 'command', func: 'setVolume', args: [15] }), YOUTUBE);
    expect(player()).toBe(frame);
    expect(JSON.parse(localStorage.getItem(MUSIC_KEY) ?? '{}')).toEqual({ volume: 15, muted: false });
  });

  it('asks nothing of YouTube while the music is off here', () => {
    localStorage.setItem(MUSIC_KEY, '{"volume":40,"muted":true}');
    showPlayer();
    expect(player()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn the music on' }));
    expect(player()).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn the music off on this computer' }));
    expect(player()).toBeNull();
  });

  it('goes back to where the office is when it falls behind, but not at once after a start', () => {
    showPlayer();
    const post = vi.spyOn(player()!.contentWindow!, 'postMessage');
    const moves = () => post.mock.calls.filter(([message]) => String(message).includes('seekTo'));
    says({ event: 'infoDelivery', info: { playerState: 1, currentTime: 20 } });
    expect(moves()).toHaveLength(0);
    act(() => { vi.advanceTimersByTime(11_000); });
    says({ event: 'infoDelivery', info: { playerState: 1, currentTime: 40 } });
    expect(moves()).toHaveLength(0);
    says({ event: 'infoDelivery', info: { playerState: 1, currentTime: 31 } });
    expect(moves()).toHaveLength(1);
    expect(String(moves()[0][0])).toContain('41');
  });

  it('keeps the video out of sight, and offers to start a song that did not start', () => {
    showPlayer();
    expect(player()).toHaveClass('opacity-0', 'pointer-events-none');
    expect(player()).toHaveAttribute('tabindex', '-1');
    const post = vi.spyOn(player()!.contentWindow!, 'postMessage');
    says({ event: 'initialDelivery', info: { playerState: -1, currentTime: 0 } });
    expect(screen.queryByRole('button', { name: 'Start' })).toBeNull();
    act(() => { vi.advanceTimersByTime(4_000); });
    post.mockClear();
    fireEvent.click(screen.getByRole('button', { name: 'Start' }));
    expect(post.mock.calls.map(([message]) => JSON.parse(String(message)).func)).toEqual(['seekTo', 'playVideo']);
    says({ event: 'infoDelivery', info: { playerState: 1, currentTime: 34 } });
    expect(screen.queryByRole('button', { name: 'Start' })).toBeNull();
    // A song that ended a little early is no reason to start it again.
    says({ event: 'infoDelivery', info: { playerState: 0 } });
    act(() => { vi.advanceTimersByTime(5_000); });
    expect(screen.queryByRole('button', { name: 'Start' })).toBeNull();
  });

  it('says when YouTube refuses the song and offers it there; another origin says nothing', () => {
    showPlayer();
    says({ event: 'onError', info: 150 }, 'https://evil.example');
    expect(player()).not.toBeNull();
    says({ event: 'onError', info: 150 });
    expect(player()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open on YouTube' }));
    expect(openUrl).toHaveBeenCalledWith('https://www.youtube.com/watch?v=aaaaaaaaaaa');
  });

  it('says when YouTube never answers', () => {
    showPlayer();
    act(() => { vi.advanceTimersByTime(15_000); });
    expect(player()).toBeNull();
    expect(screen.getByRole('status')).toHaveTextContent('could not be reached');
  });

  it('goes on to the next song by itself and is quiet after the last', () => {
    const { onChoose } = showPlayer({ plays: [...PLAYS, { id: 8, song: 'two', by: 'me', start: NOW + 173_000, seconds: 100 }] });
    says({ event: 'initialDelivery', info: { playerState: 1, currentTime: 30 } });
    act(() => { vi.advanceTimersByTime(164_000); });
    expect(document.querySelectorAll('iframe')).toHaveLength(1);
    // The next song's player opens before the start, beside the one that still plays, and waits.
    act(() => { vi.advanceTimersByTime(2_000); });
    expect(document.querySelectorAll('iframe')).toHaveLength(2);
    act(() => { vi.advanceTimersByTime(4_000); });
    const ready = player();
    const src = new URL(ready?.src ?? '');
    expect(src.pathname).toBe('/embed/bbbbbbbbbbb');
    expect(src.searchParams.get('autoplay')).toBe('0');
    const post = vi.spyOn(ready!.contentWindow!, 'postMessage');
    const told = () => post.mock.calls.map(([message]) => JSON.parse(String(message)).func).filter(Boolean);
    says({ event: 'initialDelivery', info: { playerState: 5, currentTime: 0 } });
    expect(told()).toEqual(['setVolume']);
    act(() => { vi.advanceTimersByTime(2_900); });
    expect(told()).toEqual(['setVolume']);
    act(() => { vi.advanceTimersByTime(100); });
    expect(told()).toEqual(['setVolume', 'playVideo']);
    expect(player()).toBe(ready);
    expect(screen.queryByRole('button', { name: 'Start' })).toBeNull();
    act(() => { vi.advanceTimersByTime(100_000); });
    expect(player()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Play music' }));
    expect(onChoose).toHaveBeenCalled();
  });

  it('starts a song whose player was ready too late from where the office is', () => {
    showPlayer({ plays: [{ id: 9, song: 'two', by: 'me', start: NOW + 3_000, seconds: 100 }] });
    const post = vi.spyOn(player()!.contentWindow!, 'postMessage');
    act(() => { vi.advanceTimersByTime(5_000); });
    post.mockClear();
    says({ event: 'initialDelivery', info: { playerState: 5, currentTime: 0 } });
    const told = post.mock.calls.map(([message]) => JSON.parse(String(message)));
    expect(told.map(({ func }) => func)).toEqual(['setVolume', 'seekTo', 'playVideo']);
    expect(told[1].args[0]).toBe(2);
  });

  it('takes no room on the other tabs while nothing plays', () => {
    const { container } = showPlayer({ plays: [] }, false);
    expect(container).toBeEmptyDOMElement();
  });
});

describe('the music on every page', () => {
  function Pages() {
    const navigate = useNavigate();
    return (
      <>
        <button type="button" onClick={() => navigate('/board')}>Board</button>
        <RailMusic onOpenOffice={() => navigate('/office')} />
      </>
    );
  }
  const show = (from: string, change: Partial<MusicBox> = {}) => {
    view = officeView(change);
    return render(<MemoryRouter initialEntries={[from]}><OfficeMusicProvider><Pages /></OfficeMusicProvider></MemoryRouter>);
  };

  it('goes on from page to page without loading the song again', () => {
    show('/office');
    const frame = player();
    expect(frame).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Board' }));
    expect(player()).toBe(frame);
  });

  it('shows the song at the foot of the rail, with its own volume, and nothing while the box is quiet', () => {
    const { unmount } = show('/sessions/new');
    expect(screen.getByText('First')).toBeInTheDocument();
    expect(screen.getByText(/Ayşe/)).toBeInTheDocument();
    fireEvent.change(screen.getByRole('slider'), { target: { value: '10' } });
    expect(JSON.parse(localStorage.getItem(MUSIC_KEY) ?? '{}').volume).toBe(10);
    unmount();
    show('/sessions/new', { plays: [] });
    expect(screen.queryByRole('region')).toBeNull();
    expect(player()).toBeNull();
  });

  it('keeps the way back in the song it was turned off in, and is gone from the next', () => {
    const { unmount } = show('/board');
    fireEvent.click(screen.getByRole('button', { name: 'Turn the music off on this computer' }));
    expect(player()).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn the music on' }));
    expect(player()).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Turn the music off on this computer' }));
    unmount();
    show('/board');
    expect(screen.queryByRole('region')).toBeNull();
  });

  it('plays on a paired device only while its Office page is open', () => {
    remote.page = true;
    show('/office');
    expect(player()).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Board' }));
    expect(player()).toBeNull();
    expect(screen.queryByRole('region')).toBeNull();
  });
});

describe('MusicDialog', () => {
  const show = (change: Partial<MusicBox> = {}, balance = 5_000_000) => {
    const onBuyCoin = vi.fn(async () => null as string | null);
    const onPlay = vi.fn(async () => null as string | null);
    const onClose = vi.fn();
    render(
      <MusicDialog
        box={box(change)} offset={0} balance={balance} me="me" nameOf={nameOf} locale="en" blocked={null}
        onBuyCoin={onBuyCoin} onPlay={onPlay} onClose={onClose}
      />,
    );
    return { onBuyCoin, onPlay, onClose };
  };

  it('puts a chosen song on and closes', async () => {
    vi.useRealTimers();
    vi.spyOn(Date, 'now').mockReturnValue(NOW);
    const { onPlay, onClose } = show();
    expect(screen.getByRole('button', { name: 'Play First' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Play Second' }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onPlay).toHaveBeenCalledWith(SONGS[1]);
    vi.restoreAllMocks();
  });

  it('stays open and says why a song was refused', async () => {
    vi.useRealTimers();
    const { onPlay, onClose } = show({ plays: [] });
    onPlay.mockResolvedValue('Full.');
    fireEvent.click(screen.getByRole('button', { name: 'Play Second' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Full.');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('says when the admin left no song in the box', () => {
    show({ songs: [], plays: [] });
    expect(screen.getByText('The box has no songs yet.')).toBeInTheDocument();
  });

  it('wants a coin first, and enough tokens for one', () => {
    const { onBuyCoin } = show({ coins: 0, plays: [] });
    expect(screen.getByRole('button', { name: 'Play Second' })).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: /Buy a coin/ }));
    expect(onBuyCoin).toHaveBeenCalled();
  });

  it('sells no coin to someone without the tokens', () => {
    show({ coins: 0, plays: [] }, 1);
    expect(screen.getByRole('button', { name: /Buy a coin/ })).toBeDisabled();
  });
});

describe('the menu of the music box', () => {
  const t = (key: string) => key;
  const none = { onAct: vi.fn(), onMove: vi.fn(), onPutAway: vi.fn() };
  const pick = { target: 'jukebox', act: null, thing: null, x: 0, y: 0 };
  const music = (change: Partial<MusicMenu> = {}): MusicMenu => ({
    playing: null, coins: 0, coinPrice: 10, balance: 10, locale: 'en', onChoose: vi.fn(), onBuyCoin: vi.fn(), ...change,
  });
  const disabled = (menu: MusicMenu | null, blocked: string | null = null) =>
    roomMenuEntries(pick, 'me', null, blocked, t, none, null, menu).flatMap(entry => ('label' in entry ? [[entry.id, entry.disabled]] : []));

  it('offers the songs and a coin', () => {
    expect(disabled(music())).toEqual([['music.play', false], ['music.coin', false]]);
    expect(disabled(music({ balance: 9 }))).toEqual([['music.play', false], ['music.coin', true]]);
    expect(disabled(music(), 'no')).toEqual([['music.play', true], ['music.coin', true]]);
    expect(disabled(null)).toEqual([]);
  });
});
