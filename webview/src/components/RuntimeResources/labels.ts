import { useMemo } from 'react';
import { useTranslation } from '@/i18n';
import type enAibridge from '@/i18n/locales/en/aibridge.json';

export type RuntimeLabels = (typeof enAibridge)['runtime'];

/** Runtime/queue labels from `aibridge:runtime` (preloaded, so this never suspends). */
export function useRuntimeLabels(): RuntimeLabels {
  const { t, i18n } = useTranslation('aibridge');
  // Named so the memo follows a language switch even when `t` keeps its identity.
  const language = i18n.language;
  return useMemo(() => t('runtime', { returnObjects: true, lng: language }) as unknown as RuntimeLabels, [t, language]);
}
