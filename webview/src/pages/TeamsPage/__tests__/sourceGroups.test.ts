import { describe, expect, it } from 'vitest';
import type { NativeItemSource } from '@/shared';
import { groupBySource } from '../sourceGroups';

interface Item { name: string; source: NativeItemSource; plugin?: string }

const group = (items: Item[]) => groupBySource(items, item => item.source, item => item.plugin)
  .map(({ key, source, plugin, items: listed }) => ({ key, source, plugin, names: listed.map(item => item.name) }));

describe('groupBySource', () => {
  it('lists the user\'s own first, then each plugin in the order it first appears, then the app\'s', () => {
    expect(group([
      { name: 'reviewer', source: 'app' },
      { name: 'gis', source: 'plugin', plugin: 'maps' },
      { name: 'mine', source: 'user' },
      { name: 'lint', source: 'plugin', plugin: 'tools' },
      { name: 'tiles', source: 'plugin', plugin: 'maps' },
      { name: 'debugger', source: 'app' },
    ])).toEqual([
      { key: 'user', source: 'user', plugin: undefined, names: ['mine'] },
      { key: 'plugin-0', source: 'plugin', plugin: 'maps', names: ['gis', 'tiles'] },
      { key: 'plugin-1', source: 'plugin', plugin: 'tools', names: ['lint'] },
      { key: 'app', source: 'app', plugin: undefined, names: ['reviewer', 'debugger'] },
    ]);
  });

  it('leaves out a source with nothing in it', () => {
    expect(group([{ name: 'reviewer', source: 'app' }]).map(entry => entry.key)).toEqual(['app']);
    expect(group([])).toEqual([]);
  });

  it('keeps a plugin item without a plugin name in a group of its own', () => {
    expect(group([{ name: 'odd', source: 'plugin' }])).toEqual([
      { key: 'plugin-0', source: 'plugin', plugin: '', names: ['odd'] },
    ]);
  });
});
