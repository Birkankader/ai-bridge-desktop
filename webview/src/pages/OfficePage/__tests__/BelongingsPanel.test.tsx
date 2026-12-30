import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { BelongingsPanel } from '../BelongingsPanel';
import type { OfficeShop, OfficeView } from '../officeTypes';

vi.mock('../room/thumbnails', () => ({
  keptThumbnail: () => undefined,
  drawThumbnails: () => Promise.resolve(),
}));

const shop: OfficeShop = {
  items: [
    { id: 'top.polo', slot: 'top', price: 5, area: 'wear' },
    { id: 'hat.cap', slot: 'hat', price: 5, area: 'wear' },
    { id: 'hat.flatcap', slot: 'hat', price: 5, area: 'wear' },
    { id: 'deco.duck', slot: 'deco', price: 4 },
    { id: 'lamp.lava', slot: 'lamp', price: 4 },
    { id: 'seating.sofa', slot: 'seating', price: 20, area: 'room' },
  ],
  wallet: { earned: 0, spent: 0, balance: 0 },
  owned: ['top.polo', 'hat.cap', 'deco.duck', 'lamp.lava'],
  copies: {},
  equipped: { top: 'top.polo', lamp: 'lamp.lava' },
};
const things = [
  { id: 1, item: 'seating.sofa', owner: 'ada', place: { x: 1, z: 1, turn: 0 } },
  { id: 2, item: 'seating.sofa', owner: 'bo', place: { x: 3, z: 1, turn: 0 } },
];

const done = () => Promise.resolve({ view: {} as OfficeView, refused: undefined });
const props = {
  shop, things, me: 'ada', connected: true, night: false, area: 'wear' as const,
  onArea: vi.fn(), equip: vi.fn(done), spotFor: vi.fn(() => ({ slot: 'deco', place: null })), onArrange: vi.fn(),
  onPlace: vi.fn(), putAway: vi.fn(done), onShop: vi.fn(),
};

describe('BelongingsPanel', () => {
  beforeEach(() => vi.clearAllMocks());

  it('puts a piece of clothing on and takes it off with one click, and lists only what the user has', async () => {
    render(<BelongingsPanel {...props} />);
    expect(screen.queryByRole('button', { name: /Flat cap/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: /Cap/ }));
    await waitFor(() => expect(props.equip).toHaveBeenCalledWith('hat', 'hat.cap'));
    const polo = screen.getByRole('button', { name: /Polo shirt/ });
    expect(polo).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() => expect(polo).toBeEnabled());
    fireEvent.click(polo);
    await waitFor(() => expect(props.equip).toHaveBeenLastCalledWith('top', null));
  });

  it('puts a thing on the desk and takes one off it, and starts arranging', async () => {
    render(<BelongingsPanel {...props} area="desk" />);
    fireEvent.click(screen.getByRole('button', { name: 'Put on the desk: Rubber duck' }));
    await waitFor(() => expect(props.equip).toHaveBeenCalledWith('deco', 'deco.duck'));
    const lamp = screen.getByRole('button', { name: 'Take off the desk: Lava lamp' });
    await waitFor(() => expect(lamp).toBeEnabled());
    fireEvent.click(lamp);
    await waitFor(() => expect(props.equip).toHaveBeenLastCalledWith('lamp', null));
    fireEvent.click(screen.getByRole('button', { name: 'Arrange my desk' }));
    expect(props.onArrange).toHaveBeenCalled();
  });

  it('lists what the office admin gave, which the shop does not sell', async () => {
    const given = { id: 'drink.raki', slot: 'drink', price: 0, only: 'given' as const };
    render(<BelongingsPanel {...props} area="desk" shop={{ ...shop, items: [...shop.items, given], owned: ['drink.raki'], equipped: { drink: 'drink.raki' } }} />);
    fireEvent.click(screen.getByRole('button', { name: 'Take off the desk: Small rakı' }));
    await waitFor(() => expect(props.equip).toHaveBeenCalledWith('drink', null));
  });

  it('says when the desk has no room', () => {
    render(<BelongingsPanel {...props} area="desk" spotFor={() => null} />);
    expect(screen.getByRole('button', { name: 'Put on the desk: Rubber duck' })).toBeDisabled();
  });

  it('moves and puts away only what the user bought for the office', async () => {
    render(<BelongingsPanel {...props} area="room" />);
    expect(screen.getAllByRole('listitem')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Move' }));
    expect(props.onPlace).toHaveBeenCalledWith({ item: 'seating.sofa', id: 1, place: { x: 1, z: 1, turn: 0 } });
    fireEvent.click(screen.getByRole('button', { name: 'Put away' }));
    await waitFor(() => expect(props.putAway).toHaveBeenCalledWith(1));
  });

  it('leads to the shop where there is nothing yet', () => {
    render(<BelongingsPanel {...props} shop={{ ...shop, owned: [] }} />);
    fireEvent.click(screen.getByRole('button', { name: 'Go to the shop' }));
    expect(props.onShop).toHaveBeenCalledWith('wear');
  });
});
