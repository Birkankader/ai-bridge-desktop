// Every locale catalog, loaded eagerly for tests that check keys across
// languages. The app itself loads catalogs on demand (see ../config.ts), so the
// exhaustive set lives here rather than in the startup bundle.
const modules = import.meta.glob('../locales/*/*.json', { eager: true }) as Record<string, { default: Record<string, unknown> }>;

export const resources: Record<string, Record<string, Record<string, unknown>>> = {};
for (const [path, module] of Object.entries(modules)) {
  const match = path.match(/locales\/([^/]+)\/([^/]+)\.json$/)!;
  (resources[match[1]] ??= {})[match[2]] = module.default;
}
