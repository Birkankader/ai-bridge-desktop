import { afterEach, describe, expect, it } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { i18n } from '@/i18n';
import { useRuntimeLabels, type RuntimeLabels } from '../labels';

/** The 43 labels that used to be hard-coded in en/tr tables inside labels.ts. */
const LABEL_KEYS: Array<keyof RuntimeLabels> = [
  'title', 'close', 'backend', 'cli', 'cpu', 'memory', 'limit', 'limitHint',
  'active', 'queued', 'starting', 'running', 'stopping', 'completed', 'cancelled', 'failed',
  'cancel', 'stop', 'empty', 'noCli', 'sampling', 'local', 'updated', 'loading',
  'process', 'disconnected', 'connectedViews', 'queuedHint', 'startingHint', 'cancelledHint',
  'queue', 'select', 'merge', 'moveUp', 'moveDown', 'drag', 'actions', 'expand', 'collapse',
  'steer', 'steerHint', 'delivering', 'queuedAttachment',
];

describe('useRuntimeLabels', () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it('serves every label from aibridge:runtime, in English by default', () => {
    const { result } = renderHook(() => useRuntimeLabels());

    expect(LABEL_KEYS).toHaveLength(43);
    for (const key of LABEL_KEYS) {
      expect(result.current[key], key).toEqual(expect.any(String));
      expect(result.current[key], key).not.toBe('');
    }
    expect(result.current.title).toBe('Resources & tasks');
    expect(result.current.steer).toBe('Send now');
    expect(result.current.loadFailed).toBe('Queued tasks could not be loaded.');
    expect(result.current.retry).toBe('Retry');
  });

  it('keeps the Turkish table that used to live in labels.ts', async () => {
    await act(() => i18n.changeLanguage('tr'));
    const { result } = renderHook(() => useRuntimeLabels());

    expect(result.current.title).toBe('Kaynaklar ve görevler');
    expect(result.current.queuedAttachment).toBe('Ekli mesaj');
  });

  it('translates the other shipped languages instead of falling back to English', async () => {
    await act(() => i18n.changeLanguage('de'));
    const { result } = renderHook(() => useRuntimeLabels());

    expect(result.current.title).toBe('Ressourcen & Aufgaben');
    expect(result.current.steer).not.toBe('Send now');
  });

  it('switches with the interface language and keeps one object per language', async () => {
    const { result, rerender } = renderHook(() => useRuntimeLabels());
    const english = result.current;
    rerender();
    expect(result.current).toBe(english);

    await act(() => i18n.changeLanguage('tr'));

    expect(result.current).not.toBe(english);
    expect(result.current.title).toBe('Kaynaklar ve görevler');
  });
});
