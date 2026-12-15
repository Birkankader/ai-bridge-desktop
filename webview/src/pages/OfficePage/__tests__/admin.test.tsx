import { useState } from 'react';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { crownMark, CROWN_PATH } from '../adminMark';
import { LookPanel, withWorn } from '../LookPanel';
import { readShop, roomPeople, type FairPlay, type OfficeShop, type OfficeView, type ShopItem } from '../officeTypes';
import { PlacePanel } from '../PlacePanel';
import { CAPE, CROWN, type LookChoice } from '../room/look';
import { RoomShopPanel } from '../RoomShopPanel';
import { FairPlayLine, fairPlayNotes, itemStanding, ShopPanel } from '../ShopPanel';
import type { ShopOutcome } from '../useOffice';

// jsdom has no WebGL: no portrait and no pictures, as on a computer without it.
vi.mock('../room/portrait', () => ({
  Portrait: class {
    draw() {}
    dispose() {}
  },
}));
vi.mock('../room/thumbnails', () => ({
  keptThumbnail: () => undefined,
  drawThumbnails: () => Promise.resolve(),
}));

function view(change: Partial<OfficeView> = {}): OfficeView {
  return {
    enabled: true,
    url: 'http://office.example.com:7420',
    customUrl: null,
    builtInUrl: 'http://office.example.com:7420',
    informed: true,
    notice: null,
    me: { id: 'me', name: 'Me Myself', state: 'working' },
    status: { phase: 'connected', error: null, at: 0 },
    people: [],
    leaderboard: null,
    serverNow: null,
    every: 15,
    today: { date: '2026-12-15', input: 0, output: 0 },
    ...change,
  };
}

const NAMEPLATE: ShopItem = { id: 'deco.nameplate', slot: 'deco', price: 0, only: 'admin' };
const RACK: ShopItem = { id: 'fun.serverrack', slot: 'fun', price: 0, area: 'room', only: 'admin' };

function shop(change: Partial<OfficeShop> = {}): OfficeShop {
  return {
    items: [
      { id: 'deco.duck', slot: 'deco', price: 4_000_000 },
      NAMEPLATE,
      { id: 'fun.arcade', slot: 'fun', price: 9_000_000, area: 'room' },
      RACK,
    ],
    wallet: { earned: 0, spent: 0, balance: 0 },
    owned: [],
    equipped: {},
    admin: true,
    ...change,
  };
}

function outcome(refused?: string): ShopOutcome {
  return { view: {} as OfficeView, refused };
}

describe('what the office server says of an admin', () => {
  it("reads the shop's admin-only items, whether the user is an admin, and the fair-play numbers", () => {
    const read = readShop(view({
      shop: {
        items: [
          { id: 'deco.nameplate', slot: 'deco', price: 0, only: 'admin' },
          { id: 'deco.duck', slot: 'deco', price: 5 },
          { id: 'deco.cat', slot: 'deco', price: 5, only: 'vip' },
        ],
        wallet: { earned: 1, spent: 0, balance: 1 },
        owned: [],
        equipped: {},
        admin: true,
        fairPlay: { dailyCap: 2_000_000, today: 150_000, frozen: true, updateNeeded: true },
      } as unknown as OfficeShop,
    }));
    expect(read?.items.map(item => item.only)).toEqual(['admin', undefined, undefined]);
    expect(read?.admin).toBe(true);
    expect(read?.fairPlay).toEqual({ dailyCap: 2_000_000, today: 150_000, frozen: true, updateNeeded: true });
  });

  it('shows nothing of them from a server that does not say, and reads odd values as none', () => {
    const plain = readShop(view({ shop: { items: [], wallet: { earned: 0, spent: 0, balance: 0 }, owned: [], equipped: {} } }));
    expect(plain?.admin).toBeUndefined();
    expect(plain?.fairPlay).toBeUndefined();

    const odd = readShop(view({
      shop: {
        items: [], wallet: { earned: 0, spent: 0, balance: 0 }, owned: [], equipped: {},
        admin: 'yes', fairPlay: { dailyCap: 'lots', today: -4, frozen: 1, updateNeeded: 'no' },
      } as unknown as OfficeShop,
    }));
    expect(odd?.admin).toBeUndefined();
    expect(odd?.fairPlay).toEqual({ today: 0, dailyCap: undefined, frozen: undefined, updateNeeded: undefined });
    expect(readShop(view({ shop: { items: [], wallet: { earned: 0, spent: 0, balance: 0 }, owned: [], equipped: {}, fairPlay: [] } as unknown as OfficeShop }))?.fairPlay)
      .toBeUndefined();
  });

  it('marks the admins among the people, the user by their own shop', () => {
    const people = roomPeople(view({
      people: [
        { id: 'boss', name: 'Boss', state: 'idle', admin: true },
        { id: 'ada', name: 'Ada', state: 'idle' },
        { id: 'eve', name: 'Eve', state: 'idle', admin: 'true' as unknown as boolean },
        { id: 'me', name: 'Me Myself', state: 'working', you: true },
      ],
      shop: shop(),
    }));
    expect(people.map(person => [person.id, person.admin])).toEqual([['boss', true], ['ada', undefined], ['eve', undefined], ['me', true]]);
    // No longer an admin by the shop, whatever an older presence said.
    const demoted = roomPeople(view({ people: [{ id: 'me', name: 'Me Myself', state: 'working', you: true, admin: true }], shop: shop({ admin: undefined }) }));
    expect(demoted[0].admin).toBeUndefined();
    // Alone before the server lists anyone.
    expect(roomPeople(view({ shop: shop() }))[0].admin).toBe(true);
  });

  it('draws the crown of a name as one small picture', () => {
    const mark = crownMark();
    expect(mark.getAttribute('aria-hidden')).toBe('true');
    expect(mark.querySelector('path')?.getAttribute('d')).toBe(CROWN_PATH);
  });
});

describe("the admin's part of the figure editor", () => {
  function Panel(props: { admin?: boolean; saved?: LookChoice | null; onDraft?: (draft: LookChoice | null) => void; save?: (look: LookChoice | null) => Promise<ShopOutcome> }) {
    const [draft, setDraft] = useState<LookChoice | null>(null);
    return (
      <LookPanel
        id="me"
        saved={props.saved ?? null}
        connected
        night={false}
        keepsLooks
        admin={props.admin}
        draft={draft}
        onDraft={next => {
          props.onDraft?.(next);
          setDraft(next);
        }}
        save={props.save ?? (() => Promise.resolve(outcome()))}
      />
    );
  }

  it('is shown only to an office admin', () => {
    const { rerender } = render(<Panel />);
    expect(screen.queryByRole('group', { name: 'Crown' })).toBeNull();
    expect(screen.queryByText('Office admin')).toBeNull();
    rerender(<Panel admin />);
    expect(screen.getByRole('heading', { name: 'Office admin' })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Crown' })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Cape' })).toBeInTheDocument();
  });

  it('puts the crown and the cape on and takes them off, and saves them with the look', async () => {
    const save = vi.fn().mockResolvedValue(outcome());
    render(<Panel admin save={save} />);
    const crown = screen.getByRole('group', { name: 'Crown' });
    const cape = screen.getByRole('group', { name: 'Cape' });
    expect(within(crown).getByRole('button', { name: 'Off' })).toHaveAttribute('aria-pressed', 'true');

    fireEvent.click(within(crown).getByRole('button', { name: 'On' }));
    fireEvent.click(within(cape).getByRole('button', { name: 'On' }));
    expect(within(crown).getByRole('button', { name: 'On' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(save).toHaveBeenCalledTimes(1));
    expect(save.mock.calls[0][0]).toMatchObject({ crown: 'gold', cape: 'royal' });

    fireEvent.click(within(cape).getByRole('button', { name: 'Off' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
    expect(save.mock.calls[1][0]).toMatchObject({ crown: 'gold' });
    expect(save.mock.calls[1][0]).not.toHaveProperty('cape');
  });

  it('starts from a saved crown, and keeps it when the rest is picked at random', async () => {
    const onDraft = vi.fn();
    render(<Panel admin saved={{ crown: 'gold' }} onDraft={onDraft} />);
    await waitFor(() => expect(onDraft).toHaveBeenCalled());
    expect(within(screen.getByRole('group', { name: 'Crown' })).getByRole('button', { name: 'On' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Surprise me' }));
    const random = onDraft.mock.calls[onDraft.mock.calls.length - 1][0] as LookChoice;
    expect(random.crown).toBe('gold');
    expect(random).not.toHaveProperty('cape');
  });

  it('writes a worn piece into a look and takes it out again', () => {
    const base: LookChoice = { body: 'man' };
    expect(withWorn(base, CROWN, true)).toEqual({ body: 'man', crown: 'gold' });
    expect(withWorn({ ...base, crown: 'gold', cape: 'royal' }, CAPE, false)).toEqual({ body: 'man', crown: 'gold' });
    expect(base).toEqual({ body: 'man' });
  });
});

describe("the admin's things in the shop", () => {
  function renderShop(change: Partial<Parameters<typeof ShopPanel>[0]> = {}) {
    const props = {
      shop: shop(),
      connected: true,
      night: false,
      locale: 'en',
      selected: null as ShopItem | null,
      onSelect: vi.fn(),
      buy: vi.fn(() => Promise.resolve(outcome())),
      equip: vi.fn(() => Promise.resolve(outcome())),
      ...change,
    };
    return { props, ...render(<ShopPanel {...props} />) };
  }

  it('marks a thing only an admin can have, and says it is free', () => {
    renderShop();
    const plate = screen.getByRole('button', { name: /Admin name plate/ });
    expect(within(plate).getByText('Admin')).toBeInTheDocument();
    expect(within(plate).getByText('Free')).toBeInTheDocument();
    const duck = screen.getByRole('button', { name: /Rubber duck/ });
    expect(within(duck).queryByText('Admin')).toBeNull();
    expect(within(duck).getByText('4M tokens')).toBeInTheDocument();
  });

  it('gives what is free with an empty wallet, and one in debt, at one click', async () => {
    expect(itemStanding(shop(), NAMEPLATE)).toBe('affordable');
    expect(itemStanding(shop({ wallet: { earned: 0, spent: 5, balance: -5 } }), NAMEPLATE)).toBe('affordable');
    expect(itemStanding(shop(), { id: 'deco.duck', slot: 'deco', price: 4_000_000 })).toBe('short');

    const { props } = renderShop({ selected: NAMEPLATE });
    expect(screen.getByText('Only an office admin can have this.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Take it for free' }));
    await waitFor(() => expect(props.buy).toHaveBeenCalledWith('deco.nameplate'));
    expect(await screen.findByText('Admin name plate is yours and stands on your desk.')).toBeInTheDocument();
  });

  it("says the server's refusal of someone who is no admin", async () => {
    const buy = vi.fn(() => Promise.resolve(outcome('adminOnly')));
    renderShop({ selected: NAMEPLATE, buy });
    fireEvent.click(screen.getByRole('button', { name: 'Take it for free' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('Only an office admin can have this.');
  });

  it('offers the server rack for the office with an empty wallet, and nothing that costs', () => {
    const onPlace = vi.fn();
    render(<RoomShopPanel shop={shop()} things={[]} me="me" connected night={false} locale="en" onPlace={onPlace} putAway={() => Promise.resolve(outcome())} />);
    const rack = screen.getByRole('button', { name: /Server rack/ });
    expect(rack).toBeEnabled();
    expect(within(rack).getByText('Admin')).toBeInTheDocument();
    expect(within(rack).getByText('Free')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Arcade machine/ })).toBeDisabled();
    fireEvent.click(rack);
    expect(onPlace).toHaveBeenCalledWith({ item: 'fun.serverrack' });
  });

  it('places a free thing without talk of tokens', () => {
    const handle = { move: vi.fn(), turn: vi.fn() } as unknown as Parameters<typeof PlacePanel>[0]['handle'];
    const { rerender } = render(<PlacePanel handle={handle} item="fun.serverrack" price={0} balance={0} locale="en" busy={false} error={null} onConfirm={() => undefined} onCancel={() => undefined} />);
    expect(screen.getByRole('button', { name: 'Take it for free' })).toBeEnabled();
    expect(screen.queryByText(/leave your wallet/)).toBeNull();
    rerender(<PlacePanel handle={handle} item="fun.arcade" price={9_000_000} balance={10_000_000} locale="en" busy={false} error={null} onConfirm={() => undefined} onCancel={() => undefined} />);
    expect(screen.getByRole('button', { name: 'Buy for 9M tokens' })).toBeInTheDocument();
    expect(screen.getByText(/leave your wallet/)).toBeInTheDocument();
  });
});

describe('the fair-play line by the wallet', () => {
  const line = (fairPlay: FairPlay | undefined) => render(<FairPlayLine fairPlay={fairPlay} locale="en" />);

  it('is not there for a server that says nothing', () => {
    const { container } = line(undefined);
    expect(container).toBeEmptyDOMElement();
    render(<ShopPanel shop={shop({ admin: undefined })} connected night={false} locale="en" selected={null} onSelect={() => undefined} buy={() => Promise.resolve(outcome())} equip={() => Promise.resolve(outcome())} />);
    expect(screen.queryByTestId('office-fair-play')).toBeNull();
  });

  it('says how much of today counted, of the ceiling when there is one', () => {
    const { unmount } = line({ today: 150_000, dailyCap: 2_000_000 });
    expect(screen.getByText('Counted today: 150K of 2M tokens')).toBeInTheDocument();
    expect(screen.getByTestId('office-fair-play').querySelectorAll('[data-fair]')).toHaveLength(0);
    unmount();
    line({ today: 150_000 });
    expect(screen.getByText('Counted today: 150K tokens')).toBeInTheDocument();
  });

  it('adds a sentence for each thing that keeps tokens from counting', () => {
    expect(fairPlayNotes({ today: 5 })).toEqual([]);
    expect(fairPlayNotes({ today: 5, dailyCap: 10 })).toEqual([]);
    expect(fairPlayNotes({ today: 10, dailyCap: 10 })).toEqual(['capReached']);
    expect(fairPlayNotes({ today: 12, dailyCap: 10, frozen: true, updateNeeded: true })).toEqual(['frozen', 'updateNeeded', 'capReached']);

    const { unmount } = line({ today: 2_000_000, dailyCap: 2_000_000 });
    expect(screen.getByText(/reached the most tokens that count in one day/)).toBeInTheDocument();
    unmount();
    line({ today: 0, frozen: true, updateNeeded: true });
    expect(screen.getByText(/An office admin has stopped your earning/)).toBeInTheDocument();
    expect(screen.getByText(/older than the office asks for/)).toBeInTheDocument();
  });

  it('stands in the wallet of both sides of the shop', () => {
    const fairPlay: FairPlay = { today: 1_000, dailyCap: 5_000 };
    const { unmount } = render(<ShopPanel shop={shop({ fairPlay })} connected night={false} locale="en" selected={null} onSelect={() => undefined} buy={() => Promise.resolve(outcome())} equip={() => Promise.resolve(outcome())} />);
    expect(screen.getByText('Counted today: 1K of 5K tokens')).toBeInTheDocument();
    unmount();
    render(<RoomShopPanel shop={shop({ fairPlay })} things={[]} me="me" connected night={false} locale="en" onPlace={() => undefined} putAway={() => Promise.resolve(outcome())} />);
    expect(screen.getByText('Counted today: 1K of 5K tokens')).toBeInTheDocument();
  });

  it('says that a computer nobody is at does not count, unless the office lets it', () => {
    const draw = (fairPlay: FairPlay) => render(<ShopPanel shop={shop({ fairPlay })} connected night={false} locale="en" selected={null} onSelect={() => undefined} buy={() => Promise.resolve(outcome())} equip={() => Promise.resolve(outcome())} />);
    const { unmount } = draw({ today: 0 });
    expect(screen.getByText(/unused for half an hour, does not count/)).toBeInTheDocument();
    unmount();
    draw({ today: 0, countsUnattended: true });
    expect(screen.queryByText(/unused for half an hour/)).not.toBeInTheDocument();
    expect(screen.getByText(/What a scheduled task uses does not count/)).toBeInTheDocument();

    const said = (countsUnattended: unknown) => readShop(view({ shop: { ...shop(), fairPlay: { today: 0, countsUnattended } } as never }))?.fairPlay?.countsUnattended;
    expect(said(true)).toBe(true);
    expect(said('yes')).toBeUndefined();
    expect(said(false)).toBeUndefined();
  });
});
