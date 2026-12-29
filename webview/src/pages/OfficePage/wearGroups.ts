import type { ShopItem } from './officeTypes';

/**
 * How the shop and the user's own things lay the clothes out: by what they are, as a shop's rails are, not by
 * the place on the figure they go on. A fan's kit is found with its scarf, a dress apart from the shirts.
 */
export const WEAR_GROUPS = ['shirts', 'knitwear', 'jackets', 'suits', 'dresses', 'trousers', 'skirts', 'hats', 'scarves', 'fan'] as const;
export type WearGroup = (typeof WEAR_GROUPS)[number];

/** Whom a piece is cut for. Anyone may wear anything; the shop only narrows what it lists. */
export const CUTS = ['all', 'men', 'women'] as const;
export type Cut = (typeof CUTS)[number];

const TOPS: Readonly<Record<string, WearGroup>> = {
  dressshirt: 'shirts', breton: 'shirts', polo: 'shirts', linen: 'shirts', lumberjack: 'shirts', hawaiian: 'shirts',
  hoodie: 'knitwear', rollneck: 'knitwear', argyle: 'knitwear', tracksuit: 'knitwear', xmassweater: 'knitwear', reindeer: 'knitwear',
  raincoat: 'jackets', denim: 'jackets', varsity: 'jackets', bomber: 'jackets', leather: 'jackets', peacoat: 'jackets',
  waistcoat: 'suits', blazer: 'suits', suit: 'suits', tuxedo: 'suits',
  sundress: 'dresses', polkadress: 'dresses', blackdress: 'dresses', sequindress: 'dresses', gown: 'dresses',
};
const FANS: ReadonlySet<string> = new Set(['turkiye', 'fenerbahce', 'galatasaray', 'besiktas']);
const SLOTS: Readonly<Record<string, WearGroup>> = { trousers: 'trousers', skirt: 'skirts', hat: 'hats', scarf: 'scarves' };
/** What the men's side lists beside what suits everyone, and the women's side leaves out. */
const MENS: ReadonlySet<string> = new Set([
  'top.polo', 'top.linen', 'top.lumberjack', 'top.argyle', 'top.peacoat', 'top.waistcoat', 'top.blazer', 'top.suit', 'top.tuxedo',
  'trousers.chinos', 'trousers.cargo', 'trousers.plaid', 'trousers.suit', 'trousers.shorts', 'hat.captain', 'hat.flatcap',
]);

/** The group a piece of clothing hangs in, or null for an id of none. */
export function wearGroup(id: string): WearGroup | null {
  const [slot, name = ''] = id.split('.');
  if ((slot === 'top' || slot === 'scarf') && FANS.has(name)) return 'fan';
  if (slot === 'top') return TOPS[name] ?? null;
  return SLOTS[slot] ?? null;
}

/** Whether the shop lists a piece on one side. */
export function inCut(id: string, cut: Cut): boolean {
  if (cut === 'men') return wearGroup(id) !== 'dresses' && wearGroup(id) !== 'skirts';
  return cut !== 'women' || !MENS.has(id);
}

/** The clothes by group, in the order of the groups; one of no known group hangs with the shirts. */
export function groupClothes<T extends Pick<ShopItem, 'id'>>(items: readonly T[]): { group: WearGroup; items: T[] }[] {
  return WEAR_GROUPS
    .map(group => ({ group, items: items.filter(item => (wearGroup(item.id) ?? 'shirts') === group) }))
    .filter(entry => entry.items.length > 0);
}
