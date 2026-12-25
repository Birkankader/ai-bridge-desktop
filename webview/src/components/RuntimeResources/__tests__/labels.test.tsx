import { afterEach, describe, expect, it } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { i18n } from '@/i18n';
import { useRuntimeLabels, type RuntimeLabels } from '../labels';

/** The 40 labels still in use of the ones that were hard-coded in en/tr tables inside labels.ts. */
const LABEL_KEYS: Array<keyof RuntimeLabels> = [
  'title', 'close', 'backend', 'cli', 'cpu', 'memory', 'limit', 'limitHint',
  'active', 'queued', 'starting', 'running', 'stopping', 'completed', 'cancelled', 'failed',
  'cancel', 'stop', 'empty', 'noCli', 'sampling', 'local', 'updated', 'loading',
  'process', 'disconnected', 'connectedViews',
  'queue', 'select', 'merge', 'moveUp', 'moveDown', 'drag', 'actions', 'expand', 'collapse',
  'steer', 'steerHint', 'delivering', 'queuedAttachment',
];

describe('useRuntimeLabels', () => {
  afterEach(async () => {
    await act(() => i18n.changeLanguage('en'));
  });

  it('serves every label from aibridge:runtime, in English by default', () => {
    const { result } = renderHook(() => useRuntimeLabels());

    expect(LABEL_KEYS).toHaveLength(40);
    for (const key of LABEL_KEYS) {
      expect(result.current[key], key).toEqual(expect.any(String));
      expect(result.current[key], key).not.toBe('');
    }
    expect(result.current.title).toBe('Running chats & resources');
    expect(result.current.steer).toBe('Send now');
    expect(result.current.loadFailed).toBe('The queued messages could not be loaded.');
    expect(result.current.retry).toBe('Retry');
  });

  it('keeps the Turkish table that used to live in labels.ts', async () => {
    await act(() => i18n.changeLanguage('tr'));
    const { result } = renderHook(() => useRuntimeLabels());

    expect(result.current.title).toBe('Çalışan sohbetler ve kaynaklar');
    expect(result.current.queuedAttachment).toBe('Ekli mesaj');
  });

  it('switches with the interface language and keeps one object per language', async () => {
    const { result, rerender } = renderHook(() => useRuntimeLabels());
    const english = result.current;
    rerender();
    expect(result.current).toBe(english);

    await act(() => i18n.changeLanguage('tr'));

    expect(result.current).not.toBe(english);
    expect(result.current.title).toBe('Çalışan sohbetler ve kaynaklar');
  });
});
