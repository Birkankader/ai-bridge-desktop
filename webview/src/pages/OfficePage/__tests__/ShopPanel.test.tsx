import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import type { OfficeShop, OfficeView, ShopItem } from '../officeTypes';
import { drawableItems, itemStanding, ShopPanel } from '../ShopPanel';
import type { ShopOutcome } from '../useOffice';
import { chooseValue } from '@/components/Select/__tests__/choose';

// jsdom has no WebGL: the shop shows its items without pictures, as such a computer does.
vi.mock('../room/thumbnails', () => ({
  keptThumbnail: () => undefined,
  drawThumbnails: () => Promise.resolve(),
}));

function shop(change: Partial<OfficeShop> = {}): OfficeShop {
  return {
    items: [
      { id: 'deco.duck', slot: 'deco', price: 4_000_000 },
      { id: 'monitor.wide', slot: 'monitor', price: 60_000_000 },
      { id: 'lamp.lava', slot: 'lamp', price: 22_000_000 },
      { id: 'deco.unicorn', slot: 'deco', price: 1 },
    ],
    wallet: { earned: 30_000_000, spent: 4_000_000, balance: 26_000_000 },
    owned: ['deco.duck'],
    equipped: { deco: 'deco.duck' },
    creditDays: 31,
    ...change,
  };
}

const LAVA: ShopItem = { id: 'lamp.lava', slot: 'lamp', price: 22_000_000 };

function outcome(refused?: string): ShopOutcome {
  return { view: {} as OfficeView, refused };
}

function renderPanel(change: Partial<Parameters<typeof ShopPanel>[0]> = {}) {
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

const PAD: ShopItem = { id: 'mousepad.leopard', slot: 'mousepad', price: 8_000_000, colors: ['brown', 'purple', 'blue', 'plaid'] };

describe('ShopPanel and a thing that is only given', () => {
  it('does not list it, not even for someone who has it', () => {
    const RAKI: ShopItem = { id: 'drink.raki', slot: 'drink', price: 0, only: 'given' };
    renderPanel({ shop: shop({ items: [LAVA, RAKI], owned: ['drink.raki'], equipped: { drink: 'drink.raki' } }) });
    expect(screen.getByRole('button', { name: /Lava lamp/ })).toBeInTheDocument();
    expect(screen.queryByText('Small rakı')).toBeNull();
  });
});

describe('ShopPanel colours', () => {
  it('buys a thing in the colour chosen for it, offering only colours it can draw', async () => {
    const { props } = renderPanel({ shop: shop({ items: [PAD] }), selected: PAD, color: 'purple', onColor: vi.fn() });
    expect(screen.getByRole('button', { name: 'Purple' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('group', { name: 'Colour' }).querySelectorAll('button')).toHaveLength(3);
    fireEvent.click(screen.getByRole('button', { name: 'Blue' }));
    expect(props.onColor).toHaveBeenCalledWith('blue');
    expect(props.equip).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Buy for 8M tokens' }));
    fireEvent.click(screen.getByRole('button', { name: 'Buy' }));
    await waitFor(() => expect(props.buy).toHaveBeenCalledWith('mousepad.leopard.purple'));
  });

  it('changes the colour of the one on the desk at once and keeps it chosen', async () => {
    const { props } = renderPanel({
      shop: shop({ items: [PAD], owned: [PAD.id], equipped: { mousepad: 'mousepad.leopard.blue' } }),
      selected: PAD,
      onColor: vi.fn(),
    });
    expect(screen.getByRole('button', { name: 'Blue' })).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(screen.getByRole('button', { name: 'Blue' }));
    expect(props.equip).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Brown' }));
    await waitFor(() => expect(props.equip).toHaveBeenCalledWith('mousepad', 'mousepad.leopard'));
    expect(props.onSelect).not.toHaveBeenCalled();
    expect(props.buy).not.toHaveBeenCalled();
  });

  it('offers no colours for a thing of one look', () => {
    renderPanel({ selected: LAVA });
    expect(screen.queryByRole('group', { name: 'Colour' })).toBeNull();
  });
});

describe('ShopPanel', () => {
  it('lists only items this app can draw, in the order of the desk', () => {
    expect(drawableItems(shop()).map(item => item.id)).toEqual(['monitor.wide', 'lamp.lava', 'deco.duck']);
    expect(drawableItems(null)).toEqual([]);
    expect(itemStanding(shop(), { id: 'deco.duck', slot: 'deco', price: 1 })).toBe('equipped');
    expect(itemStanding(shop({ equipped: {} }), { id: 'deco.duck', slot: 'deco', price: 1 })).toBe('owned');
    expect(itemStanding(shop(), LAVA)).toBe('affordable');
    expect(itemStanding(shop(), { id: 'monitor.wide', slot: 'monitor', price: 60_000_000 })).toBe('short');
  });

  it('says why there is nothing to buy while not connected or without a shop', () => {
    renderPanel({ connected: false });
    expect(screen.getByText('The shop opens while you are connected to the office.')).toBeInTheDocument();
  });

  it('shows the balance and chooses an item to try on the desk', () => {
    const { props } = renderPanel();
    expect(screen.getByText(/^26M/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /Lava lamp/ }));
    expect(props.onSelect).toHaveBeenCalledWith(LAVA);
  });

  it('buys only after a second click, and says what the server refused', async () => {
    const buy = vi.fn(() => Promise.resolve(outcome('notEnough')));
    renderPanel({ selected: LAVA, buy });
    fireEvent.click(screen.getByRole('button', { name: 'Buy for 22M tokens' }));
    expect(buy).not.toHaveBeenCalled();
    expect(screen.getByText('22M tokens leave your wallet; 4M stay.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Buy' }));
    expect(buy).toHaveBeenCalledWith('lamp.lava');
    expect(await screen.findByRole('alert')).toHaveTextContent('You do not have enough tokens for that yet.');
  });

  it('puts an owned item on the desk and takes the one there off', async () => {
    const equip = vi.fn(() => Promise.resolve(outcome()));
    const duck: ShopItem = { id: 'deco.duck', slot: 'deco', price: 4_000_000 };
    const { props, rerender } = renderPanel({ selected: duck, equip });
    fireEvent.click(screen.getByRole('button', { name: 'Take off the desk' }));
    await waitFor(() => expect(equip).toHaveBeenCalledWith('deco', null));
    expect(props.onSelect).toHaveBeenCalledWith(null);
    rerender(<ShopPanel {...props} shop={shop({ equipped: {} })} selected={duck} equip={equip} />);
    fireEvent.click(screen.getByRole('button', { name: 'Put on the desk' }));
    await waitFor(() => expect(equip).toHaveBeenCalledWith('deco', 'deco.duck'));
  });

  it('says how many tokens an item still needs', () => {
    renderPanel({ selected: { id: 'monitor.wide', slot: 'monitor', price: 60_000_000 } });
    expect(screen.getByText('34M tokens more to go.')).toBeInTheDocument();
  });

  it('buys another of a kind into a copy where the desk has room, and not where it has none', async () => {
    const buy = vi.fn(() => Promise.resolve(outcome()));
    const duck: ShopItem = { id: 'deco.duck', slot: 'deco', price: 4_000_000 };
    const spot = { slot: 'deco.2', place: { x: 0.4, z: 0.1, turn: 0 } };
    const many = shop({ copies: {} });
    const { props, rerender } = renderPanel({ shop: many, selected: duck, buy, spot });
    expect(screen.getByRole('button', { name: 'Take off the desk' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Buy another for 4M tokens' }));
    fireEvent.click(screen.getByRole('button', { name: 'Buy' }));
    await waitFor(() => expect(buy).toHaveBeenCalledWith('deco.duck', spot));
    // Bought, it stands on the desk and is let go of, so no one more is tried beside it.
    await waitFor(() => expect(props.onSelect).toHaveBeenCalledWith(null));
    expect(screen.getByRole('status')).toHaveTextContent('Rubber duck is yours and stands on your desk.');

    rerender(<ShopPanel {...props} shop={many} selected={duck} buy={buy} spot={null} />);
    expect(screen.getByRole('button', { name: 'Buy another for 4M tokens' })).toBeDisabled();
    expect(screen.getByText(/There is no room for it on your desk/)).toBeInTheDocument();

    // From an office server that keeps one of each, what the user has is not sold again.
    rerender(<ShopPanel {...props} shop={shop()} selected={duck} buy={buy} spot={{ slot: 'deco', place: null }} />);
    expect(screen.queryByRole('button', { name: /Buy another/ })).not.toBeInTheDocument();
  });

  it('counts the copies the user has and takes the last one off first', async () => {
    const equip = vi.fn(() => Promise.resolve(outcome()));
    const duck: ShopItem = { id: 'deco.duck', slot: 'deco', price: 4_000_000 };
    renderPanel({ shop: shop({ copies: { 'deco.duck': 1 }, equipped: { deco: 'deco.duck', 'deco.2': 'deco.duck' } }), selected: duck, equip, spot: null });
    expect(screen.getByText('On the desk ×2')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Take off the desk' }));
    await waitFor(() => expect(equip).toHaveBeenCalledWith('deco.2', null));
  });

  it('puts one the user has off the desk into a copy at its place', async () => {
    const equip = vi.fn(() => Promise.resolve(outcome()));
    const duck: ShopItem = { id: 'deco.duck', slot: 'deco', price: 4_000_000 };
    const place = { x: -0.2, z: 0.05, turn: 0 };
    renderPanel({ shop: shop({ copies: { 'deco.duck': 1 } }), selected: duck, equip, spot: { slot: 'deco.2', place } });
    fireEvent.click(screen.getByRole('button', { name: 'Put on the desk' }));
    await waitFor(() => expect(equip).toHaveBeenCalledWith('deco.2', 'deco.duck', place));
  });

  it('lays the clothes out by kind, and narrows them to a kind or a side', () => {
    const wear = (id: string, more: Partial<ShopItem> = {}): ShopItem => ({ id, slot: id.split('.')[0], area: 'wear', price: 1_000_000, ...more });
    const items = [wear('top.gown'), wear('hat.cap'), wear('top.polo'), wear('top.xmassweater', { season: 'newyear' }), wear('trousers.jeans')];
    renderPanel({ shop: shop({ items }), area: 'wear' });
    const shelves = () => screen.getAllByRole('heading', { level: 3 }).map(heading => heading.textContent);
    expect(shelves()).toEqual(['T-shirts and shirts1', 'Jumpers and sweatshirts1', 'Dresses1', 'Trousers and shorts1', 'Hats1']);
    chooseValue(screen.getByRole('combobox', { name: 'Whom for' }), 'men');
    expect(shelves()).not.toContain('Dresses1');
    chooseValue(screen.getByRole('combobox', { name: 'What to show' }), 'trousers');
    expect(shelves()).toEqual(['Trousers and shorts1']);
    chooseValue(screen.getByRole('combobox', { name: 'What to show' }), 'newyear');
    expect(shelves()).toEqual(['Jumpers and sweatshirts1']);
  });

  it('offers to arrange the desk only when the office server keeps arrangements', () => {
    renderPanel();
    expect(screen.queryByRole('button', { name: 'Arrange my desk' })).not.toBeInTheDocument();
    const onArrange = vi.fn();
    renderPanel({ onArrange });
    fireEvent.click(screen.getByRole('button', { name: 'Arrange my desk' }));
    expect(onArrange).toHaveBeenCalled();
  });
});
