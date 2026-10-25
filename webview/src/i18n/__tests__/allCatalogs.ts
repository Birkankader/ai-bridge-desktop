// Every locale catalog, loaded eagerly for tests that check keys across
// languages. The app itself loads catalogs on demand (see ../config.ts), so the
// exhaustive set lives here rather than in the startup bundle.
const modules = import.meta.glob('../locales/*/*.json', { eager: true }) as Record<string, { default: Record<string, unknown> }>;

export const resources: Record<string, Record<string, Record<string, unknown>>> = {};

/**
 * A catalog read as nested keys, for tests that walk paths of any depth. A leaf
 * is really a string and a missing key reads as undefined, so tests compare
 * values (toBe, toBeTruthy) rather than call methods on them.
 */
export interface CatalogTree {
  readonly [key: string]: CatalogTree;
}
for (const [path, module] of Object.entries(modules)) {
  const match = path.match(/locales\/([^/]+)\/([^/]+)\.json$/)!;
  (resources[match[1]] ??= {})[match[2]] = module.default;
}
