import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import enOffice from '../../../i18n/locales/en/office.json';
import trOffice from '../../../i18n/locales/tr/office.json';
import { boughtParts, buildDesk, deskKey, PLACES } from '../room/desk';
import { deskCount, shownColor, takeOffKey } from '../room/deskSpots';
import { colorsOf, inColor, ITEM_COLORS, splitColor } from '../room/itemColors';
import { buildItem, defaultPart, DESK_SLOTS, ITEMS, itemSlot, type DeskSlot, type ItemContext } from '../room/items';
import { lookOf } from '../room/look';
import { DAY, Geometries, Materials } from '../room/materials';
import { buildGiftModel, buildHeldModel, HELD } from '../room/giftModels';
import { GIFTS, isGiftItem } from '../room/gifts';
import { DESK_HEIGHT, type Screens } from '../room/props';
import { buildRoomItem, canWater, liesFlat, ROOM_ITEMS, ROOM_SLOTS, roomItemSlot, type RoomItemContext } from '../room/roomItems';
import { readWear, WEAR_SLOTS, wearSlot } from '../room/wear';
// `?raw` rather than node:fs, which the webview's types do not include.
import catalogText from '../../../../../desktop/crates/ai-bridge-office-server/src/catalog.json?raw';

/** The office server's own catalog: the ids it sells are the ids this app must draw. */
const catalog = JSON.parse(catalogText) as { items: { id: string; slot: string; price: number; area?: string; lasts?: number; colors?: string[] }[] };
/** What the server sells for a desk, what for the office, what to wear, and what to send someone. */
const deskCatalog = catalog.items.filter(item => item.area === undefined);
const roomCatalog = catalog.items.filter(item => item.area === 'room');
const wearCatalog = catalog.items.filter(item => item.area === 'wear');
const giftCatalog = catalog.items.filter(item => item.area === 'gift');

/**
 * The server's refusal codes (`Refusal::code` in the office server's state.rs), and the two of an
 * interaction (`tooFast` from the server's chat, `noInteractions` from the core for a server without them).
 */
const REFUSALS = [
  'unknownInstall', 'unknownItem', 'unknownSlot', 'wrongSlot', 'wrongArea', 'owned', 'notOwned', 'notEnough',
  'unknownThing', 'notYours', 'roomFull', 'tooMany', 'tooManyCopies', 'tooManyPlaces', 'placeOffDesk', 'noInteractions', 'tooFast',
  'adminOnly', 'notForSale', 'banned',
];

function lookup(catalogJson: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>(
    (node, key) => (node && typeof node === 'object' ? (node as Record<string, unknown>)[key] : undefined),
    catalogJson,
  );
}

function fakeScreens(): Screens {
  return {
    code: new THREE.CanvasTexture(document.createElement('canvas')),
    idle: new THREE.MeshBasicMaterial(),
    off: new THREE.MeshStandardMaterial(),
    dispose() {},
  };
}

let materials: Materials;
let geometries: Geometries;
let screens: Screens;

function context(): ItemContext {
  return {
    palette: DAY,
    materials,
    geometries,
    screens,
    look: lookOf('someone'),
    seed: 7,
    own: material => materials.own(material),
  };
}

beforeEach(() => {
  // jsdom draws no canvas: the clock and the screens then draw nothing, as on a computer without one.
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
  materials = new Materials();
  geometries = new Geometries();
  screens = fakeScreens();
});

afterEach(() => {
  materials.dispose();
  geometries.dispose();
  vi.restoreAllMocks();
});

/** The refusals of a gift (`POST /v1/gift`), and the core's for a server without gifts. */
const GIFT_REFUSALS = [
  'selfGift', 'notHere', 'alreadySent', 'deskFull', 'tooFast', 'giftLimit', 'giftsOff', 'unknownPerson', 'noGifts', 'muted', 'notEnough',
];

/** What the office server (and the core, for a server older than snowmen) answers to a snowman refused. */
const SNOW_REFUSALS = ['snowFull', 'tooTall', 'unknownSnowman', 'noSnow', 'tooFast', 'noSnowmen'];

describe('the shop catalog and the gifts', () => {
  it('draws every gift the office server sells, and none it does not', () => {
    expect(giftCatalog.length).toBeGreaterThan(0);
    expect(Object.keys(GIFTS).sort()).toEqual(giftCatalog.map(item => item.id).sort());
    for (const item of giftCatalog) {
      expect(isGiftItem(item.id), item.id).toBe(true);
      expect(item.slot === 'drink' || item.slot === 'food', item.id).toBe(true);
      expect(GIFTS[item.id as keyof typeof GIFTS], item.id).toBe(item.slot === 'drink' ? 'drink' : 'eat');
      expect(item.lasts, item.id).toBeGreaterThan(0);
      expect(item.price, item.id).toBeGreaterThan(0);
    }
    expect(isGiftItem('toString')).toBe(false);
  });

  it('builds every gift standing on its foot, small enough for a corner of a desk, and what a sip lifts', () => {
    for (const item of giftCatalog) {
      if (!isGiftItem(item.id)) continue;
      for (const level of [1, 0.5, 0]) {
        const model = buildGiftModel(item.id, materials, geometries);
        model.setLevel(level);
        model.group.updateMatrixWorld(true);
        const box = new THREE.Box3().setFromObject(model.group, true);
        expect(box.isEmpty(), item.id).toBe(false);
        expect(box.min.y, item.id).toBeGreaterThan(-0.005);
        expect(box.max.y, item.id).toBeLessThan(0.2);
        expect(box.max.x - box.min.x, item.id).toBeLessThan(0.2);
        expect(box.max.z - box.min.z, item.id).toBeLessThan(0.2);
      }
      const held = buildHeldModel(item.id, materials, geometries);
      expect(held.lifted, item.id).not.toBeNull();
      expect(HELD[item.id].height, item.id).toBeGreaterThan(0);
    }
  });

  it('names every refusal of a gift in English and Turkish', () => {
    for (const strings of [enOffice, trOffice]) {
      for (const code of GIFT_REFUSALS) expect(lookup(strings, `gifts.refused.${code}`), code).toEqual(expect.any(String));
    }
  });

  it('names every refusal of the snow in English and Turkish', () => {
    for (const strings of [enOffice, trOffice]) {
      for (const code of SNOW_REFUSALS) expect(lookup(strings, `snow.refused.${code}`), code).toEqual(expect.any(String));
    }
  });
});

describe('the shop catalog and the clothes', () => {
  it('draws every piece of clothing the office server sells, in its own slot', () => {
    expect(wearCatalog.length).toBeGreaterThan(0);
    expect([...WEAR_SLOTS].sort()).toEqual([...new Set(wearCatalog.map(item => item.slot))].sort());
    for (const item of wearCatalog) {
      expect(wearSlot(item.id), item.id).toBe(item.slot);
      expect(readWear({ [item.slot]: item.id }), item.id).toEqual({ [item.slot]: item.id });
    }
  });

  it('shares no slot with a desk', () => {
    for (const slot of WEAR_SLOTS) expect(DESK_SLOTS as readonly string[]).not.toContain(slot);
  });
});

describe('the shop catalog and the desk', () => {
  it('has a model for every item the office server sells for a desk, and none it does not', () => {
    const sold = deskCatalog.map(item => item.id).sort();
    expect(Object.keys(ITEMS).sort()).toEqual(sold);
    for (const item of deskCatalog) expect(itemSlot(item.id)).toBe(item.slot);
  });

  it('has the same slots as the catalog, each with a place on the desk', () => {
    expect([...DESK_SLOTS].sort()).toEqual([...new Set(deskCatalog.map(item => item.slot))].sort());
    for (const slot of DESK_SLOTS) expect(PLACES[slot]).toBeDefined();
  });

  it('names every item, slot and refusal in English and Turkish', () => {
    for (const strings of [enOffice, trOffice]) {
      for (const item of catalog.items) expect(lookup(strings, `shop.items.${item.id}`), item.id).toEqual(expect.any(String));
      for (const slot of DESK_SLOTS) expect(lookup(strings, `shop.slots.${slot}`), slot).toEqual(expect.any(String));
      for (const slot of ROOM_SLOTS) expect(lookup(strings, `roomShop.slots.${slot}`), slot).toEqual(expect.any(String));
      for (const slot of WEAR_SLOTS) expect(lookup(strings, `shop.slots.${slot}`), slot).toEqual(expect.any(String));
      for (const slot of DESK_SLOTS) expect(lookup(strings, `arrange.slot.${slot}`), slot).toEqual(expect.any(String));
      for (const code of REFUSALS) expect(lookup(strings, `shop.refused.${code}`), code).toEqual(expect.any(String));
    }
  });

  it('builds every item with its foot on the desk top and something to see', () => {
    for (const id of Object.keys(ITEMS)) {
      const part = buildItem(id, context());
      expect(part, id).not.toBeNull();
      const object = part!.object;
      part!.update?.(2);
      object.updateMatrixWorld(true);
      // Precise: a rotated box of a round thing would reach below what the thing does.
      const box = new THREE.Box3().setFromObject(object, true);
      expect(box.isEmpty(), id).toBe(false);
      // Nothing sinks into the desk, and nothing floats far above it.
      expect(box.min.y, id).toBeGreaterThan(-0.005);
      expect(box.min.y, id).toBeLessThan(0.15);
      // Nothing is wider than one person's part of the desk.
      expect(box.max.x - box.min.x, id).toBeLessThan(1.7);
    }
  });

  it('draws every colour the office server keeps a thing in, in the same order, and names it', () => {
    const colored = Object.fromEntries(catalog.items.filter(item => item.colors).map(item => [item.id, item.colors]));
    expect(Object.fromEntries(Object.keys(ITEM_COLORS).map(id => [id, colorsOf(id)]))).toEqual(colored);
    const looks = new Set<string>();
    for (const [id, colors] of Object.entries(colored)) {
      for (const color of colors!) {
        for (const strings of [enOffice, trOffice]) expect(lookup(strings, `shop.colors.${color}`), color).toEqual(expect.any(String));
        const shown = inColor(id, color);
        expect(itemSlot(shown), shown).toBe(itemSlot(id));
        const tones: string[] = [];
        buildItem(shown, context())!.object.traverse(node => {
          if (node instanceof THREE.Mesh) tones.push((node.material as THREE.MeshStandardMaterial).color.getHexString());
        });
        looks.add(tones.join());
      }
      expect(looks.size, id).toBe(colors!.length);
      looks.clear();
    }
  });

  it('keeps one id for a thing in its first colour, and counts a thing whatever its colour', () => {
    expect(inColor('mousepad.leopard', 'brown')).toBe('mousepad.leopard');
    expect(inColor('mousepad.leopard', null)).toBe('mousepad.leopard');
    expect(inColor('lamp.arm', 'blue')).toBe('lamp.arm');
    expect(splitColor('mousepad.leopard.blue')).toEqual({ item: 'mousepad.leopard', color: 'blue' });
    const desk = { mousepad: 'mousepad.leopard.blue', 'mousepad.2': 'mousepad.leopard.red' };
    expect(deskCount('mousepad.leopard', ['mousepad.leopard'], { 'mousepad.leopard': 1 }, desk)).toEqual({ owned: 2, onDesk: 2 });
    expect(takeOffKey('mousepad.leopard', desk)).toBe('mousepad.2');
    expect(shownColor('mousepad.leopard', desk, 'green')).toBe('red');
    expect(shownColor('mousepad.leopard', {}, 'green')).toBe('green');
    expect(deskKey(desk)).not.toBe(deskKey({ ...desk, mousepad: 'mousepad.leopard' }));
  });

  it("tells what someone bought for their desk from what every desk has", () => {
    const items = { mousepad: 'mousepad.leopard.blue', 'plant.2': 'plant.cactus', lamp: 'plant.cactus', deco: 'deco.unicorn' };
    const desk = buildDesk(lookOf('someone'), items, 7, { palette: DAY, materials, geometries, screens });
    expect(boughtParts(desk, items).map(({ key, item }) => [key, item])).toEqual([['mousepad', 'mousepad.leopard.blue'], ['plant.2', 'plant.cactus']]);
    expect(boughtParts(desk, undefined)).toEqual([]);
  });

  it('knows nothing of ids it does not sell', () => {
    expect(itemSlot('lamp.arm.blue')).toBeNull();
    // A colour of a newer version is drawn in the thing's own look.
    expect(buildItem('mousepad.leopard.plaid', context())).not.toBeNull();
    expect(itemSlot('monitor.hologram')).toBeNull();
    expect(itemSlot('toString')).toBeNull();
    expect(buildItem('constructor', context())).toBeNull();
  });

  it('gives every desk a monitor, a keyboard, a mouse and a mug, and nothing in the shop-only slots', () => {
    for (const slot of ['monitor', 'keyboard', 'mouse', 'drink'] as const) expect(defaultPart(slot, context()), slot).not.toBeNull();
    for (const slot of ['mousepad', 'audio', 'deco', 'gadget'] as const) expect(defaultPart(slot, context()), slot).toBeNull();
  });
});

describe('the shop catalog and the lounge', () => {
  function roomContext(): RoomItemContext {
    return { palette: DAY, materials, geometries, own: material => materials.own(material) };
  }

  it('has a model for every item the office server sells for the office, and none it does not', () => {
    expect(Object.keys(ROOM_ITEMS).sort()).toEqual(roomCatalog.map(item => item.id).sort());
    for (const item of roomCatalog) expect(roomItemSlot(item.id), item.id).toBe(item.slot);
    expect([...ROOM_SLOTS].sort()).toEqual([...new Set(roomCatalog.map(item => item.slot))].sort());
  });

  it('keeps the desk and the lounge apart', () => {
    for (const item of roomCatalog) expect(itemSlot(item.id), item.id).toBeNull();
    for (const item of deskCatalog) expect(roomItemSlot(item.id), item.id).toBeNull();
    expect(roomItemSlot('toString')).toBeNull();
    expect(buildRoomItem('constructor', roomContext())).toBeNull();
  });

  it('builds every thing standing on the floor, no larger than a corner of the lounge', () => {
    for (const id of Object.keys(ROOM_ITEMS)) {
      const part = buildRoomItem(id, roomContext());
      expect(part, id).not.toBeNull();
      part!.update?.(2);
      part!.object.updateMatrixWorld(true);
      const box = new THREE.Box3().setFromObject(part!.object, true);
      expect(box.isEmpty(), id).toBe(false);
      expect(box.min.y, id).toBeGreaterThan(-0.005);
      expect(box.min.y, id).toBeLessThan(0.05);
      expect(box.max.x - box.min.x, id).toBeLessThan(3);
      expect(box.max.z - box.min.z, id).toBeLessThan(3);
      expect(box.max.y, id).toBeLessThan(liesFlat(id) ? 0.05 : 2.6);
    }
  });

  it('waters only the plants', () => {
    expect(Object.keys(ROOM_ITEMS).filter(canWater).sort()).toEqual(roomCatalog.filter(item => item.slot === 'greenery').map(item => item.id).sort());
  });
});

describe('buildDesk', () => {
  function deskOf(items?: Record<string, string>) {
    return buildDesk(lookOf('someone'), items, 7, { palette: DAY, materials, geometries, screens });
  }

  it('puts a bought item in its slot instead of what the desk had', () => {
    const plain = deskOf();
    const fancy = deskOf({ monitor: 'monitor.triple', deco: 'deco.duck' });
    expect(fancy.group.children.length).toBe(plain.group.children.length + 1);
    const box = new THREE.Box3().setFromObject(fancy.group);
    expect(box.max.x - box.min.x).toBeGreaterThan(1);
  });

  it('leaves a slot as it was for an unknown item or one in the wrong slot', () => {
    expect(deskKey({ monitor: 'monitor.hologram', lamp: 'deco.duck' })).toBe('');
    expect(deskKey({ deco: 'deco.duck', monitor: 'monitor.wide' })).toBe('monitor=monitor.wide;deco=deco.duck');
    expect(deskKey(undefined)).toBe('');
    const desk = deskOf({ monitor: 'monitor.hologram' });
    expect(desk.group.children.length).toBe(deskOf().group.children.length);
  });

  it('lifts the mouse, and on a desk mat the keyboard too, onto the mat', () => {
    const mouseY = (desk: ReturnType<typeof deskOf>) =>
      desk.group.children.find(child => child.position.x === PLACES.mouse.x && child.position.y > DESK_HEIGHT)?.position.y;
    expect(mouseY(deskOf())).toBeUndefined();
    expect(mouseY(deskOf({ mousepad: 'mousepad.basic' }))).toBeGreaterThan(DESK_HEIGHT);
    const keyboardLifted = (desk: ReturnType<typeof deskOf>) =>
      desk.group.children.some(child => child.position.x === 0 && child.position.z === PLACES.keyboard.z && child.position.y > DESK_HEIGHT);
    expect(keyboardLifted(deskOf({ mousepad: 'mousepad.basic' }))).toBe(false);
    expect(keyboardLifted(deskOf({ mousepad: 'mousepad.deskmat' }))).toBe(true);
  });

  it('shows code on every screen while working and lets go of its own materials', () => {
    const desk = deskOf({ monitor: 'monitor.dual', gadget: 'gadget.laptop' });
    desk.setState('working');
    desk.update(3);
    const screensShown: THREE.Material[] = [];
    desk.group.traverse(object => {
      if (object instanceof THREE.Mesh && object.material instanceof THREE.MeshBasicMaterial && object.material.map) {
        screensShown.push(object.material);
      }
    });
    expect(screensShown.length).toBe(3);
    desk.setState('offline');
    let off = 0;
    desk.group.traverse(object => {
      if (object instanceof THREE.Mesh && object.material === screens.off) off += 1;
    });
    expect(off).toBe(3);
    const release = vi.spyOn(materials, 'release');
    desk.dispose();
    expect(release).toHaveBeenCalledTimes(3);
  });

  it('hides the plain mug while its owner holds it', () => {
    const desk = deskOf();
    const mugs = () => {
      let visible = 0;
      desk.group.children.forEach(child => {
        if (child.position.x === PLACES.drink.x && child.visible) visible += 1;
      });
      return visible;
    };
    desk.setState('working');
    expect(mugs()).toBe(1);
    desk.setState('idle');
    expect(mugs()).toBe(0);
  });

  it('stands each thing where its owner put it, and the rest in their standard places', () => {
    const desk = buildDesk(lookOf('someone'), { mousepad: 'mousepad.basic' }, 7, { palette: DAY, materials, geometries, screens }, {
      mouse: { x: -0.5, z: 0.2, turn: 1 },
    });
    const mouse = desk.parts.get('mouse')!;
    expect([mouse.position.x, mouse.position.z, mouse.rotation.y]).toEqual([-0.5, 0.2, 1]);
    expect(desk.placeOf('mouse')).toEqual({ x: -0.5, z: 0.2, turn: 1 });
    expect(desk.placeOf('keyboard')).toEqual(PLACES.keyboard);
    expect(desk.placeOf('audio')).toBeNull();
    // Off the pad, the mouse stands on the desk.
    expect(mouse.position.y).toBe(DESK_HEIGHT);
  });

  it('lifts onto the mat whatever has its middle on it, as things are moved', () => {
    const desk = deskOf({ mousepad: 'mousepad.basic' });
    const y = (slot: DeskSlot) => desk.parts.get(slot)!.position.y;
    expect(y('mouse')).toBeGreaterThan(DESK_HEIGHT);
    expect(y('mousepad')).toBe(DESK_HEIGHT);
    desk.setPlace('mouse', { x: -0.6, z: 0.1, turn: 0 });
    expect(y('mouse')).toBe(DESK_HEIGHT);
    desk.setPlace('drink', { ...PLACES.mousepad });
    expect(y('drink')).toBeGreaterThan(DESK_HEIGHT);
    // The pad moved from under the mug to under the keyboard lifts the keyboard instead.
    desk.setPlace('mousepad', { ...PLACES.keyboard });
    expect(y('drink')).toBe(DESK_HEIGHT);
    expect(y('keyboard')).toBeGreaterThan(DESK_HEIGHT);
    desk.restore();
    expect(desk.placeOf('mouse')).toEqual(PLACES.mouse);
    expect(y('mouse')).toBeGreaterThan(DESK_HEIGHT);
    expect(y('keyboard')).toBe(DESK_HEIGHT);
  });

  it("lays a desk mat under the keyboard and the mouse, reaching left of the mouse's place", () => {
    const pad = deskOf({ mousepad: 'mousepad.deskmat' }).footprintOf('mousepad')!;
    expect(PLACES.mousepad.x + pad.minX).toBeLessThan(PLACES.keyboard.x - 0.2);
    expect(PLACES.mousepad.x + pad.maxX).toBeGreaterThan(PLACES.mouse.x);
  });

  it('shows the mug while the desk is arranged, whatever its owner does', () => {
    const desk = deskOf();
    const mug = desk.parts.get('drink')!;
    desk.setState('idle');
    expect(mug.visible).toBe(false);
    desk.reveal(true);
    expect(mug.visible).toBe(true);
    desk.setState('idle');
    expect(mug.visible).toBe(true);
    desk.reveal(false);
    expect(mug.visible).toBe(false);
  });
});
