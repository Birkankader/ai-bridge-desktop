import { describe, expect, it, vi } from 'vitest';
import i18next from 'i18next';
import { createCatalogBackend, createCatalogLoader } from '../loadCatalog';

describe('lazy translation catalogs', () => {
  it('loads only requested language/namespace and shares concurrent requests', async () => {
    const tr = vi.fn(async () => ({ default: { title: 'Ayarlar' } }));
    const en = vi.fn(async () => ({ default: { title: 'Settings' } }));
    const other = vi.fn(async () => ({ default: {} }));
    const load = createCatalogLoader({
      './locales/tr/settings.json': tr, './locales/en/settings.json': en,
      './locales/de/settings.json': other, './locales/tr/chat.json': other,
    });
    const first = load('tr', 'settings');
    expect(load('tr', 'settings')).toBe(first);
    expect(await first).toEqual({ title: 'Ayarlar' });
    expect(await load('en', 'settings')).toEqual({ title: 'Settings' });
    expect(tr).toHaveBeenCalledTimes(1);
    expect(en).toHaveBeenCalledTimes(1);
    expect(other).not.toHaveBeenCalled();
  });

  it('retries a failed local chunk instead of caching the rejection', async () => {
    const source = vi.fn().mockRejectedValueOnce(new Error('chunk unavailable')).mockResolvedValue({ default: { ready: true } });
    const load = createCatalogLoader({ './locales/tr/common.json': source });
    await expect(load('tr', 'common')).rejects.toThrow('chunk unavailable');
    await expect(load('tr', 'common')).resolves.toEqual({ ready: true });
    expect(source).toHaveBeenCalledTimes(2);
  });

  it('rejects absent catalogs without requesting an arbitrary path', async () => {
    await expect(createCatalogLoader({})('../unknown', 'common')).rejects.toThrow('Translation catalog unavailable');
  });
});

describe('catalog backend', () => {
  function instance(modules: Parameters<typeof createCatalogBackend>[0]) {
    const i18n = i18next.createInstance();
    // retryTimeout 1 ms: the real backoff starts at 350 ms.
    const ready = i18n.use(createCatalogBackend(modules)).init({
      lng: 'tr', fallbackLng: false, ns: ['chat'], defaultNS: 'chat', retryTimeout: 1,
    });
    return { i18n, ready };
  }

  it('lets i18next retry a chunk that failed to arrive', async () => {
    const chunk = vi.fn()
      .mockRejectedValueOnce(new Error('chunk unavailable'))
      .mockResolvedValue({ default: { title: 'Sohbet' } });
    const { i18n, ready } = instance({ './locales/tr/chat.json': chunk });
    await ready;

    expect(i18n.t('title')).toBe('Sohbet');
    expect(chunk).toHaveBeenCalledTimes(2);
  });

  it('does not retry a catalog that does not exist', async () => {
    const callback = vi.fn();
    createCatalogBackend({}).read('xx', 'chat', callback);

    await vi.waitFor(() => expect(callback).toHaveBeenCalled());
    expect(callback.mock.calls[0][1]).toBe(false);
  });
});
