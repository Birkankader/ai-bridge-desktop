import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import catalogText from '../../../../../desktop/crates/ai-bridge-office-server/src/catalog.json?raw';
import turkish from '@/i18n/locales/tr/office.json';
import english from '@/i18n/locales/en/office.json';
import { CampaignCards, DiscountBadge, Price } from '../Campaigns';
import { MusicDialog } from '../MusicDialog';
import { discountOf, readShop, type Campaign, type OfficeShop, type OfficeView } from '../officeTypes';
import { readMusic } from '../room/music';
import { RoomShopPanel } from '../RoomShopPanel';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';
import { ShopPanel } from '../ShopPanel';

vi.mock('../room/thumbnails', () => ({
  keptThumbnail: () => undefined,
  drawThumbnails: () => Promise.resolve(),
}));

const CAMPAIGN: Campaign = {
  id: 1,
  name: 'New Year sale',
  until: '2027-01-06',
  percent: 30,
  spent: 45_000_000,
  freebies: [
    { item: 'deco.snowglobe', at: 0, got: true },
    { item: 'coin', at: 40_000_000, got: false },
    { item: 'top.reindeer', at: 150_000_000, got: false },
    { item: 'seating.rocking', at: 1, got: true },
  ],
};

function shop(change: Partial<OfficeShop> = {}): OfficeShop {
  return {
    items: [
      { id: 'lamp.lava', slot: 'lamp', price: 22_000_000 },
      { id: 'lamp.star', slot: 'lamp', price: 11_200_000, was: 16_000_000, season: 'newyear' },
      { id: 'furniture.fireplace', slot: 'furniture', price: 49_000_000, was: 70_000_000, area: 'room', season: 'newyear' },
    ],
    wallet: { earned: 60_000_000, spent: 45_000_000, balance: 15_000_000 },
    owned: [],
    equipped: {},
    campaigns: [CAMPAIGN],
    ...change,
  };
}

const view = (value: unknown) => ({ shop: value }) as unknown as OfficeView;

describe('the campaigns the office server sends', () => {
  it('reads the ones it can and nothing it cannot', () => {
    const raw = {
      ...shop(),
      campaigns: [
        CAMPAIGN,
        { id: 2, name: '  Gifts  ', until: 'soon', freebies: [{ item: 'coin', at: 0 }, { item: 4, at: 0 }, null] },
        { id: 3, name: ' ' },
        'x',
      ],
    };
    const read = readShop(view(raw));
    expect(read?.campaigns).toEqual([
      CAMPAIGN,
      { id: 2, name: 'Gifts', until: undefined, percent: 0, spent: 0, freebies: [{ item: 'coin', at: 0, got: false }] },
    ]);
    expect(readShop(view({ ...shop(), campaigns: undefined }))?.campaigns).toBeUndefined();
    expect(readShop(view({ ...shop(), campaigns: [] }))?.campaigns).toBeUndefined();
  });

  it('keeps an old price only when it is higher, and says how much less that is', () => {
    const items = [{ id: 'a', slot: 'lamp', price: 5, was: 5 }, { id: 'b', slot: 'lamp', price: 5, was: 'x' }, { id: 'c', slot: 'lamp', price: 7, was: 10, season: 'summer' }];
    const read = readShop(view({ ...shop(), items }))?.items ?? [];
    expect(read.map(item => item.was)).toEqual([undefined, undefined, 10]);
    expect(read[2].season).toBeUndefined();
    expect(read.map(discountOf)).toEqual([null, null, 30]);
    expect(discountOf({ price: 999, was: 1000 })).toBe(1);
  });
});

describe('a campaign in the shop', () => {
  it('says what it takes off, its last day and how far each freebie is', () => {
    render(<CampaignCards campaigns={[CAMPAIGN]} locale="en" />);
    const card = screen.getByRole('region', { name: 'New Year sale' });
    expect(card).toHaveTextContent('30% off the things marked in the shop.');
    expect(card).toHaveTextContent('Last day: January 6');
    const rows = within(card).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('Snow globeYours');
    expect(rows[1]).toHaveTextContent('A coin for the music boxComes to you in a moment');
    expect(rows[2]).toHaveTextContent('45M of 150M tokens spent');
    expect(rows[3]).toHaveTextContent('Place it from the Office tab');
  });

  it('shows nothing without one, and no discount on a campaign that only gives', () => {
    const { container, rerender } = render(<CampaignCards campaigns={undefined} locale="en" />);
    expect(container).toBeEmptyDOMElement();
    rerender(<CampaignCards campaigns={[{ ...CAMPAIGN, percent: 0, until: undefined }]} locale="en" />);
    expect(container).not.toHaveTextContent('off');
    expect(container).not.toHaveTextContent('Last day');
  });

  it('strikes the old price through and marks how much less it is', () => {
    const item = { price: 11_200_000, was: 16_000_000 };
    const { container } = render(<><Price item={item} locale="en" /><DiscountBadge item={item} /></>);
    expect(container.querySelector('s')).toHaveTextContent('16M');
    expect(container).toHaveTextContent('instead of 16M');
    expect(container).toHaveTextContent('11.2M tokens');
    expect(container).toHaveTextContent('−30%');
  });

  it('stands in the desk shop, which can show the New Year things alone', () => {
    const props = { connected: true, night: false, locale: 'en', selected: null, onSelect: vi.fn(), buy: vi.fn(), equip: vi.fn() };
    const { rerender } = render(<ShopPanel shop={shop()} {...props} />);
    expect(screen.getByRole('region', { name: 'New Year sale' })).toBeInTheDocument();
    const things = () => screen.getAllByRole('listitem').flatMap(item => within(item).queryAllByRole('button')).map(b => b.textContent);
    expect(things()).toHaveLength(2);
    chooseValue(screen.getByRole('combobox', { name: 'What to show' }), 'newyear');
    expect(things()).toHaveLength(1);
    expect(things()[0]).toContain('−30%');
    rerender(<ShopPanel shop={shop({ items: [{ id: 'lamp.lava', slot: 'lamp', price: 1 }], campaigns: undefined })} {...props} />);
    expect(offeredOptions(screen.getByRole('combobox', { name: 'What to show' })).map(option => option.value)).not.toContain('newyear');
  });

  it('stands in the office shop with the lower price', () => {
    render(<RoomShopPanel shop={shop()} things={[]} me="ada" connected night={false} locale="en" onPlace={vi.fn()} />);
    expect(screen.getByRole('region', { name: 'New Year sale' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /fireplace/i })).toHaveTextContent('49M tokens');
  });

  it('lowers a coin of the music box', () => {
    const box = readMusic({ coinPrice: 3_500_000, coinWas: 5_000_000, coins: 0, songs: [], plays: [] });
    expect(box?.coinWas).toBe(5_000_000);
    expect(readMusic({ coinPrice: 5, coinWas: 5, coins: 0, songs: [], plays: [] })?.coinWas).toBeUndefined();
    render(<MusicDialog box={box!} offset={0} balance={9_000_000} me="ada" nameOf={id => id} locale="en" blocked={null} onBuyCoin={vi.fn()} onPlay={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByText('A coin costs 3.5M instead of 5M now.')).toBeInTheDocument();
  });
});

describe('the names of the shop', () => {
  const catalog = JSON.parse(catalogText) as { items: { id: string; name: string }[] };
  const named = (texts: { shop: { items: unknown } }, id: string) =>
    id.split('.').reduce<unknown>((at, key) => (at as Record<string, unknown> | undefined)?.[key], texts.shop.items);

  it('are the same on the admin pages as in the app in Turkish, and none is missing in English', () => {
    for (const { id, name } of catalog.items) {
      expect(named(turkish, id), id).toBe(name);
      expect(typeof named(english, id), id).toBe('string');
    }
  });
});
