/**
 * The shop's things that come in colours. One is bought once and shown in any of its colours, as often
 * as its owner likes: on a desk it is then `<slot>.<name>.<color>` (`mousepad.leopard.purple`), and its
 * own id in its first colour, as the office server keeps it. No drawing here, so it needs no renderer.
 */

/** The three colours of a leopard's coat: between the spots, inside them, and around them. */
export interface Coat {
  ground: string;
  heart: string;
  ring: string;
}

const LEOPARD: Readonly<Record<string, Coat>> = {
  brown: { ground: '#dfae6a', heart: '#b0733a', ring: '#3b2416' },
  gray: { ground: '#e6e3df', heart: '#a8a5a3', ring: '#302f35' },
  pink: { ground: '#f8b9d2', heart: '#e0699b', ring: '#5c1f3f' },
  purple: { ground: '#b99dea', heart: '#7c54c6', ring: '#2d1a54' },
  blue: { ground: '#92c2ef', heart: '#3f7fd0', ring: '#152a50' },
  green: { ground: '#a2d5a3', heart: '#4a9a5f', ring: '#173a26' },
  red: { ground: '#ef8d7f', heart: '#c83c39', ring: '#4a1013' },
};

/** Per thing that comes in colours, its colours, the first being the one its own id shows. */
export const ITEM_COLORS: Readonly<Record<string, Readonly<Record<string, Coat>>>> = {
  'mousepad.leopard': LEOPARD,
};

function own<T>(record: Readonly<Record<string, T>>, key: string): T | undefined {
  return Object.prototype.hasOwnProperty.call(record, key) ? record[key] : undefined;
}

/** The thing's own id and the colour it is in; null for its own look. */
export function splitColor(id: string): { item: string; color: string | null } {
  const [slot, name, ...color] = id.split('.');
  return color.length > 0 ? { item: `${slot}.${name}`, color: color.join('.') } : { item: id, color: null };
}

/** The colours a thing comes in, the first its own look; none for a thing of one look. */
export function colorsOf(item: string): string[] {
  return Object.keys(own(ITEM_COLORS, item) ?? {});
}

/** The colours to draw a thing in; its own look for a colour this version does not know. */
export function coatOf(item: string, color: string | null | undefined): Coat {
  const coats = own(ITEM_COLORS, item) ?? LEOPARD;
  return (color ? own(coats, color) : undefined) ?? Object.values(coats)[0];
}

/** The id of a thing in a colour, its own for its first. */
export function inColor(item: string, color: string | null | undefined): string {
  const at = color ? colorsOf(item).indexOf(color) : -1;
  return at > 0 ? `${item}.${color}` : item;
}
