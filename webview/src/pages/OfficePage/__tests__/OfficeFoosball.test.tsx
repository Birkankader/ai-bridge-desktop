import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

const send = vi.fn<(type: string, payload?: Record<string, unknown>) => Promise<unknown>>();
let push: (message: { payload: unknown }) => void = () => undefined;
const subscribe = vi.fn((_type: string, handler: (message: { payload: unknown }) => void) => {
  push = handler;
  return () => undefined;
});
const bridge = { isConnected: true, send, subscribe };
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
const toast = vi.hoisted(() => Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: toast }));
// The game itself draws with WebGL, which jsdom has not.
vi.mock('../foosball/FoosballGame', () => ({
  default: ({ names, side, level, onLeave, onClose, onAgain }: { names: string[]; side: number; level: string | null; onLeave: () => void; onClose: () => void; onAgain: () => void }) => (
    <div data-testid="game">
      {`${names.join(' - ')} ${side} ${level}`}
      <button onClick={onLeave}>leave</button>
      <button onClick={onClose}>close</button>
      <button onClick={onAgain}>again</button>
    </div>
  ),
}));

import { roomMenuEntries, type FoosballMenu } from '../RoomMenu';
import { OfficeFoosballProvider, useOfficeFoosball } from '../foosball/OfficeFoosball';

const T0 = 1_000_000;
const PEOPLE = [
  { id: 'me', name: 'Ayşe', state: 'idle' }, { id: 'can', name: 'Can', state: 'idle' }, { id: 'ece', name: 'Ece', state: 'offline' },
];
const match = (over: Record<string, unknown> = {}) => ({ id: 5, table: 3, by: 'me', stage: 'playing', since: T0, score: [0, 0], ...over });
const view = (foosball: Record<string, unknown> | null) => ({
  enabled: true, me: { user: 'me', id: 'me' }, status: { phase: 'connected' }, people: PEOPLE, serverTime: T0,
  foosball: foosball && { coinPrice: 500, coins: 1, matches: [], wins: [], ...foosball },
});

function Opener() {
  const { open, foosball } = useOfficeFoosball();
  return <button disabled={!foosball} onClick={() => open(3, 'can')}>open</button>;
}

async function office(first: unknown) {
  send.mockImplementation(async type => (type === 'GET_OFFICE' ? first : {}));
  render(<OfficeFoosballProvider><Opener /></OfficeFoosballProvider>);
  await act(async () => {});
}

const told = async (next: unknown) => act(async () => push({ payload: next }));
const asked = (type: string) => send.mock.calls.filter(([one]) => one === type).map(([, payload]) => payload);

beforeEach(() => {
  send.mockReset();
  toast.mockReset();
  toast.error.mockReset();
  window.sessionStorage.clear();
  window.localStorage.clear();
});

describe('foosball in the app', () => {
  it('offers nothing in an office without it', async () => {
    await office(view(null));
    expect(screen.getByText('open')).toBeDisabled();
  });

  it('starts a game against the computer at the level chosen, and puts it over the window', async () => {
    await office(view({ keeper: 'can', share: 25 }));
    fireEvent.click(screen.getByText('open'));
    const dialog = screen.getByRole('dialog', { name: 'Foosball' });
    expect(dialog).toHaveTextContent('25% of every coin goes to Can');
    fireEvent.click(within(dialog).getByRole('tab', { name: 'Hard' }));
    const playing = view({ coins: 0, matches: [match()] });
    send.mockResolvedValue({ ...playing, match: match() });
    await act(async () => { fireEvent.click(within(dialog).getByRole('button', { name: 'Play' })); });
    expect(asked('START_OFFICE_FOOSBALL')).toEqual([{ table: 3 }]);
    expect(await screen.findByTestId('game')).toHaveTextContent('Ayşe - Computer (Hard) 0 hard');
    expect(screen.queryByRole('dialog', { name: 'Foosball' })).toBeNull();

    fireEvent.click(screen.getByText('leave'));
    expect(asked('LEAVE_OFFICE_FOOSBALL')).toEqual([{ match: 5 }]);
    expect(screen.queryByTestId('game')).toBeNull();
  });

  it('needs a coin first, sold where the coins are shown', async () => {
    await office(view({ coins: 0 }));
    fireEvent.click(screen.getByText('open'));
    const play = screen.getByRole('button', { name: 'Play' });
    expect(play).toBeDisabled();
    expect(play).toHaveAttribute('title', 'Buy a coin first.');
    expect(screen.getByRole('button', { name: 'Invite Can to foosball' })).toBeDisabled();
  });

  it('calls a colleague, waits, and says when they do not want to', async () => {
    await office(view({}));
    fireEvent.click(screen.getByText('open'));
    expect(screen.getByRole('button', { name: 'Invite Ece to foosball' })).toBeDisabled();
    const call = match({ to: 'can', stage: 'invited', since: Date.now() });
    const waiting = { ...view({ matches: [call] }), serverTime: Date.now() };
    send.mockResolvedValue({ ...waiting, match: call });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Invite Can to foosball' })); });
    expect(asked('START_OFFICE_FOOSBALL')).toEqual([{ table: 3, to: 'can' }]);
    expect(screen.getByRole('status', { name: 'Can is invited to foosball. Waiting for an answer.' })).toBeInTheDocument();
    expect(screen.queryByTestId('game')).toBeNull();
    await told({ ...view({}), serverTime: Date.now() });
    expect(toast).toHaveBeenCalledWith('Can did not want to play now. You keep your coin.');
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('shows an invitation on any page, and accepting it starts the match on the other side', async () => {
    const call = match({ by: 'can', to: 'me', stage: 'invited' });
    await office(view({ matches: [call] }));
    const card = screen.getByRole('alertdialog', { name: 'Can invites you to foosball.' });
    const playing = view({ matches: [{ ...call, stage: 'playing' }] });
    send.mockResolvedValue({ ...playing, match: { ...call, stage: 'playing' } });
    await act(async () => { fireEvent.click(within(card).getByRole('button', { name: 'Accept' })); });
    expect(asked('ACCEPT_OFFICE_FOOSBALL')).toEqual([{ match: 5 }]);
    expect(await screen.findByTestId('game')).toHaveTextContent('Can - Ayşe 1 null');
  });

  it('declines an invitation, and says why one can no longer be taken', async () => {
    const call = match({ by: 'can', to: 'me', stage: 'invited' });
    await office(view({ matches: [call] }));
    send.mockResolvedValue({ ...view({ matches: [call] }), refused: 'unknownMatch' });
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Accept' })); });
    expect(toast.error).toHaveBeenCalledWith('This invitation is no longer valid.');
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Not now' })); });
    expect(asked('LEAVE_OFFICE_FOOSBALL')).toEqual([{ match: 5 }]);
  });

  it('a page loaded again goes on with its match, and another window leaves it alone', async () => {
    window.sessionStorage.setItem('aibridge:officeFoosball', JSON.stringify({ id: 5, level: 'easy' }));
    await office(view({ matches: [match()] }));
    expect(await screen.findByTestId('game')).toHaveTextContent('easy');
    fireEvent.click(screen.getByText('close'));
    expect(window.sessionStorage.getItem('aibridge:officeFoosball')).toBeNull();
    // Still in the view for a moment: it does not come back.
    await told(view({ matches: [match({ score: [1, 0] })] }));
    await waitFor(() => expect(screen.queryByTestId('game')).toBeNull());
  });
});

describe('the menu in the room', () => {
  const t = (key: string, options?: Record<string, unknown>) => (options ? `${key} ${JSON.stringify(options)}` : key);
  const actions = { onAct: vi.fn(), onMove: vi.fn(), onPutAway: vi.fn(), onDecorate: vi.fn() };
  const table = { id: 3, item: 'fun.foosball', owner: 'can', place: { x: 1, z: 1, turn: 0 } };
  const base: FoosballMenu = { match: null, names: ['Ayşe', 'Can'], mine: false, coins: 2, hasTable: true, personBlock: null, onPlay: vi.fn(), onResume: vi.fn() };
  const entries = (pick: object, foosball: FoosballMenu | null, blocked: string | null = null) =>
    roomMenuEntries({ x: 0, y: 0, ...pick } as never, 'me', 'Can', blocked, t as never, actions as never, null, null, foosball)
      .filter(entry => entry.id.startsWith('foosball'));

  it('offers a game on a free table, and who plays on a busy one', () => {
    const pick = { target: 'thing', thing: table };
    expect(entries(pick, base).map(entry => entry.id)).toEqual(['foosball.play']);
    expect(entries(pick, base, 'no')[0]).toMatchObject({ disabled: true, title: 'no' });
    expect(entries(pick, null)).toEqual([]);
    const playing = { ...base, match: { ...match({ to: 'can', score: [2, 1] }), end: null, winner: null } as never };
    expect(entries(pick, playing).map(entry => entry.id)).toEqual(['foosball.match']);
    expect(entries(pick, { ...playing, mine: true }).map(entry => entry.id)).toEqual(['foosball.match', 'foosball.resume']);
  });

  it('calls a colleague, not oneself, and only to a table that stands', () => {
    expect(entries({ target: 'person', person: PEOPLE[1] }, base).map(entry => entry.id)).toEqual(['foosball.call']);
    expect(entries({ target: 'person', person: PEOPLE[1] }, { ...base, personBlock: 'plays' })[0]).toMatchObject({ disabled: true });
    expect(entries({ target: 'person', person: PEOPLE[0] }, base)).toEqual([]);
    expect(entries({ target: 'person', person: PEOPLE[1] }, { ...base, hasTable: false })).toEqual([]);
  });
});
