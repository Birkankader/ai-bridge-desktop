import { describe, expect, it } from 'vitest';
import { SETTINGS_ENTRIES } from '../catalog';

// There is no Node in the desktop app. The backend answers GET_DETECTED_NODE_PATH with "unknown
// message type", so the page must not ask; the stored `nodePath` setting is left alone (it is the
// user's data, and it stays readable).

const sources = import.meta.glob('/src/**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const locales = import.meta.glob('/src/i18n/locales/*/settings.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

describe('the Node path setting is gone from the page', () => {
  it('has no settings row for it', () => {
    expect(SETTINGS_ENTRIES.map((entry) => entry.id)).not.toContain('node-path');
    expect(SETTINGS_ENTRIES.map((entry) => entry.label ?? '')).not.toContain('cli.nodePath.label');
  });

  it('never sends the request the backend does not know', () => {
    const askers = Object.entries(sources)
      .filter(([file]) => !file.includes('/__tests__/') && !file.endsWith('/shared/message-type.ts'))
      .filter(([, text]) => text.includes('GET_DETECTED_NODE_PATH'))
      .map(([file]) => file);
    expect(askers).toEqual([]);
  });

  it('has no text for it in any of the nine languages', () => {
    expect(Object.keys(locales)).toHaveLength(9);
    for (const [file, text] of Object.entries(locales)) {
      expect(JSON.parse(text).cli?.nodePath, file).toBeUndefined();
    }
  });

  it('keeps the setting key itself, so a stored value is still read', async () => {
    const { SettingKey } = await import('@/types/settings');
    expect(SettingKey.NODE_PATH).toBe('nodePath');
  });
});
