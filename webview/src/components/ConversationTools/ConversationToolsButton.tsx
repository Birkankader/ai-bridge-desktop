import { lazy, Suspense, useCallback, useState } from 'react';
import { MagnifyingGlassIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';

const Panel = lazy(() => import('./ConversationToolsPanel').then((module) => ({ default: module.ConversationToolsPanel })));

export function ConversationToolsButton() {
  const { t } = useTranslation('aibridge');
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  return <>
    <button type="button" onClick={() => setOpen(true)} aria-label={t('conversationTools.title', { defaultValue: 'Search conversations and bookmarks' })} title={t('conversationTools.title', { defaultValue: 'Search conversations and bookmarks' })} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-overlay hover:text-text-primary"><MagnifyingGlassIcon className="h-4 w-4" /></button>
    {open && <Suspense fallback={null}><Panel onClose={close} /></Suspense>}
  </>;
}
