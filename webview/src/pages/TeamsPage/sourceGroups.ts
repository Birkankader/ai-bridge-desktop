import type { NativeItemSource } from '@/shared';

/** The items of one source: the user's, one plugin's, or the app's. */
export interface SourceGroup<T> {
  key: string;
  source: NativeItemSource;
  /** The plugin's name, for a plugin's group. */
  plugin?: string;
  items: T[];
}

/**
 * A list cut by where each item comes from, in the order the Ledger lists them: the user's own, each
 * plugin's in the order they first appear, the app's. Empty groups are left out.
 */
export function groupBySource<T>(items: T[], sourceOf: (item: T) => NativeItemSource, pluginOf: (item: T) => string | null | undefined): SourceGroup<T>[] {
  const user: T[] = [];
  const app: T[] = [];
  const plugins = new Map<string, T[]>();
  for (const item of items) {
    const source = sourceOf(item);
    if (source === 'user') user.push(item);
    else if (source === 'app') app.push(item);
    else {
      const name = pluginOf(item) ?? '';
      plugins.set(name, [...(plugins.get(name) ?? []), item]);
    }
  }
  return [
    ...(user.length ? [{ key: 'user', source: 'user' as const, items: user }] : []),
    ...[...plugins].map(([plugin, list], index) => ({ key: `plugin-${index}`, source: 'plugin' as const, plugin, items: list })),
    ...(app.length ? [{ key: 'app', source: 'app' as const, items: app }] : []),
  ];
}
