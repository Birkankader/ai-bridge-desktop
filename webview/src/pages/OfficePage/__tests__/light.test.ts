import { describe, expect, it } from 'vitest';
import { LIGHT_KEY, readRoomLight, roomNight, toggledLight, writeRoomLight } from '../light';

function memory(): Storage & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return {
    data,
    get length() { return data.size; },
    clear: () => data.clear(),
    getItem: key => data.get(key) ?? null,
    key: index => [...data.keys()][index] ?? null,
    removeItem: key => { data.delete(key); },
    setItem: (key, value) => { data.set(key, value); },
  };
}

describe("the room's day and night", () => {
  it("follows the theme until the user chose, and then the choice whatever the theme", () => {
    expect(roomNight(null, false)).toBe(false);
    expect(roomNight(null, true)).toBe(true);
    expect(roomNight('night', false)).toBe(true);
    expect(roomNight('day', true)).toBe(false);
  });

  it('turns to the other one, and forgets the choice when the theme shows it anyway', () => {
    expect(toggledLight(null, false)).toBe('night');
    expect(toggledLight(null, true)).toBe('day');
    expect(toggledLight('night', false)).toBeNull();
    expect(toggledLight('day', true)).toBeNull();
    // A choice made under one theme, pressed under the other.
    expect(toggledLight('night', true)).toBe('day');
    expect(toggledLight('day', false)).toBe('night');
  });

  it('is kept per computer, and anything else read there means the theme', () => {
    const storage = memory();
    writeRoomLight('night', storage);
    expect(storage.data.get(LIGHT_KEY)).toBe('night');
    expect(readRoomLight(storage)).toBe('night');
    writeRoomLight(null, storage);
    expect(storage.data.has(LIGHT_KEY)).toBe(false);
    storage.setItem(LIGHT_KEY, 'dusk');
    expect(readRoomLight(storage)).toBeNull();
    const broken = { getItem: () => { throw new Error('denied'); } };
    expect(readRoomLight(broken)).toBeNull();
  });
});
