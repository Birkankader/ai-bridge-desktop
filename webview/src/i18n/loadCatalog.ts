import type { BackendModule } from 'i18next';

type Catalog = Record<string, unknown>;
type Modules = Record<string, () => Promise<{ default: Catalog }>>;

/** Share concurrent namespace loads. Failed chunks may be retried later. */
export function createCatalogLoader(modules: Modules) {
  const pending = new Map<string, Promise<Catalog>>();
  return (language: string, namespace: string): Promise<Catalog> => {
    const path = `./locales/${language}/${namespace}.json`;
    const load = modules[path];
    if (!load) return Promise.reject(new Error(`Translation catalog unavailable: ${language}/${namespace}`));
    let result = pending.get(path);
    if (!result) {
      result = load().then(module => module.default).catch(error => {
        pending.delete(path);
        throw error;
      });
      pending.set(path, result);
    }
    return result;
  };
}

/**
 * The i18next backend over [load]. A local chunk that failed to arrive is retried
 * by i18next itself (its backoff: five more tries from 350 ms); without that, one
 * failed request left the namespace in English for the rest of the session. A
 * catalog that does not exist is not retried.
 */
export function createCatalogBackend(modules: Modules, load = createCatalogLoader(modules)): BackendModule {
  return {
    type: 'backend',
    init() {},
    read(language, namespace, callback) {
      void load(language, namespace).then(
        data => callback(null, data),
        // i18next retries only when the second argument is truthy.
        error => callback(error, `./locales/${language}/${namespace}.json` in modules),
      );
    },
  };
}
