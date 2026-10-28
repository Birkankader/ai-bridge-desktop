import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// resolvePanelId identifies THIS window for window-scoped routing: the Tauri window label, or an id
// minted once per page load when the page has no window metadata.
const windowLabelMock = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ get label() { return windowLabelMock(); } }),
}));

import { resolvePanelId, _resetPanelIdCache } from '../resolvePanelId';

// crypto.randomUUID() is typed as a UUID template-literal, so mock values must
// be UUID-shaped (five dash-separated segments) to type-check.
const GEN_UUID_1 = '11111111-1111-1111-1111-111111111111';
const GEN_UUID_2 = '22222222-2222-2222-2222-222222222222';

function setSearch(search: string): void {
  window.history.pushState({}, '', search);
}

beforeEach(() => {
  _resetPanelIdCache();
  setSearch('/');
});

afterEach(() => {
  vi.restoreAllMocks();
  setSearch('/');
});

describe('resolvePanelId', () => {
  describe('the Tauri window label', () => {
    it('returns the window label and does not generate an id', () => {
      windowLabelMock.mockReturnValue('diff-toolu_1');
      const uuidSpy = vi.spyOn(crypto, 'randomUUID');

      expect(resolvePanelId()).toBe('diff-toolu_1');
      expect(uuidSpy).not.toHaveBeenCalled();
    });

    it('ignores a ?panelId= in the URL: the label is the identity', () => {
      windowLabelMock.mockReturnValue('main');
      setSearch('/?panelId=copied-from-somewhere');

      expect(resolvePanelId()).toBe('main');
    });
  });

  describe('a page without window metadata', () => {
    beforeEach(() => {
      windowLabelMock.mockImplementation(() => {
        throw new TypeError("Cannot read properties of undefined (reading 'metadata')");
      });
    });

    it('mints an id', () => {
      vi.spyOn(crypto, 'randomUUID').mockReturnValue(GEN_UUID_1);

      expect(resolvePanelId()).toBe(GEN_UUID_1);
    });

    it('ignores a ?panelId= in the URL and mints its own in-memory id', () => {
      setSearch('/?panelId=copied-from-opener');
      vi.spyOn(crypto, 'randomUUID').mockReturnValue(GEN_UUID_1);

      expect(resolvePanelId()).toBe(GEN_UUID_1);
    });

    it('returns the SAME id on repeated calls within one page load, generating once', () => {
      const uuidSpy = vi
        .spyOn(crypto, 'randomUUID')
        .mockReturnValueOnce(GEN_UUID_1)
        .mockReturnValueOnce(GEN_UUID_2);

      const first = resolvePanelId();
      const second = resolvePanelId();

      expect(first).toBe(GEN_UUID_1);
      expect(second).toBe(GEN_UUID_1);
      expect(uuidSpy).toHaveBeenCalledTimes(1);
    });

    it('does NOT persist to sessionStorage', () => {
      vi.spyOn(crypto, 'randomUUID').mockReturnValue(GEN_UUID_1);
      resolvePanelId();
      expect(sessionStorage.length).toBe(0);
    });

    it('a fresh JS context (a new page load) mints a DIFFERENT id', () => {
      vi.spyOn(crypto, 'randomUUID')
        .mockReturnValueOnce(GEN_UUID_1)
        .mockReturnValueOnce(GEN_UUID_2);

      const first = resolvePanelId();
      // A new page load = a new JS context = reset module-level state.
      _resetPanelIdCache();
      const second = resolvePanelId();

      expect(first).toBe(GEN_UUID_1);
      expect(second).toBe(GEN_UUID_2);
      expect(first).not.toBe(second);
    });
  });
});
