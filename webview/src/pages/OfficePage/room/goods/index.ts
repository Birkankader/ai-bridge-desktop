import type { Kit } from '../kit';
import { candles, lavender, moonLamp, neonHeart, orchid, tulips } from './bloom';
import { catTree, clothesRail, coffeeCart, giantTeddy, yogaSet } from './corner';
import { eggChair, floorMirror, vanityTable } from './furniture';
import { evilEye, fishbowl, jewelryTree, musicBox, novels, pencils, perfumes, plushBunny, vanityMirror } from './keepsakes';
import { cafeTable, roundRug, stripedRug } from './lounge';
import { raki, vikingBeer, wine } from './spirits';
import { cola, latte, macarons, strawberryCake, teaAndCookies, turkishCoffee } from './treats';
import { gifts, poinsettia, pomegranates, tombala } from './winter';

/**
 * The shop's softer things, by the ids of the office server's
 * `catalog.json`: each is made in the workshop of `kit.ts`, with its foot at the origin, facing +z.
 */

/** Builds a thing into its kit. */
export type Maker = (kit: Kit) => void;

/** What goes on a desk. */
export const DESK_GOODS: Readonly<Record<string, Maker>> = {
  'lamp.moon': moonLamp,
  'lamp.heart': neonHeart,
  'lamp.candles': candles,
  'plant.tulips': tulips,
  'plant.orchid': orchid,
  'plant.lavender': lavender,
  'plant.poinsettia': poinsettia,
  'drink.turkishcoffee': turkishCoffee,
  'drink.teacookies': teaAndCookies,
  'drink.latte': latte,
  'drink.raki': raki,
  'drink.wine': wine,
  'drink.vikingbeer': vikingBeer,
  'deco.cola': cola,
  'deco.macarons': macarons,
  'deco.strawberrycake': strawberryCake,
  'deco.vanitymirror': vanityMirror,
  'deco.jewelrytree': jewelryTree,
  'deco.perfumes': perfumes,
  'deco.bunny': plushBunny,
  'deco.musicbox': musicBox,
  'deco.books': novels,
  'deco.fishbowl': fishbowl,
  'deco.evileye': evilEye,
  'deco.gifts': gifts,
  'deco.pomegranates': pomegranates,
  'deco.tombala': tombala,
  'gadget.pencils': pencils,
};

/** What stands in the office, and how much larger than it was made: there it had to fit behind a chair. */
export const ROOM_GOODS: Readonly<Record<string, { make: Maker; scale: number }>> = {
  'seating.eggchair': { make: eggChair, scale: 1.25 },
  'seating.teddy': { make: giantTeddy, scale: 1.15 },
  'furniture.cafetable': { make: cafeTable, scale: 1 },
  'furniture.roundrug': { make: roundRug, scale: 1 },
  'furniture.stripedrug': { make: stripedRug, scale: 1 },
  'furniture.floormirror': { make: floorMirror, scale: 1.2 },
  'furniture.vanity': { make: vanityTable, scale: 1.15 },
  'furniture.clothesrail': { make: clothesRail, scale: 1.25 },
  'furniture.coffeecart': { make: coffeeCart, scale: 1.2 },
  'fun.cattree': { make: catTree, scale: 1.1 },
  'fun.yoga': { make: yogaSet, scale: 1.25 },
};
