import { lazy, Suspense, useCallback, useState } from 'react';
import { ArrowsPointingInIcon, MagnifyingGlassIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { useChatHarness } from '@/hooks/useChatHarness';
import { useCliConfigOrNull } from '@/contexts/CliConfigContext';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';

const Panel = lazy(() => import('./ConversationToolsPanel').then((module) => ({ default: module.ConversationToolsPanel })));
const Checkpoints = lazy(() => import('./NativeCheckpointsDialog').then(module => ({ default: module.NativeCheckpointsDialog })));
const Compaction = lazy(() => import('./NativeCompactionDialog').then(module => ({ default: module.NativeCompactionDialog })));

export function ConversationToolsButton() {
  const { t } = useTranslation('aibridge');
  const [open, setOpen] = useState(false);
  const [compactionOpen, setCompactionOpen] = useState(false);
  const closeCompaction = useCallback(() => setCompactionOpen(false), []);
  const close = useCallback(() => setOpen(false), []);
  const native = useChatHarness() === 'native';
  const catalog = useCliConfigOrNull();
  const advertised = catalog?.controlResponse?.response.response.capabilities;
  const capabilities = useEngineCapabilities(advertised);
  const rewind = capabilities.rewind && advertised?.rewind === true;
  const compaction = capabilities.compaction && advertised?.compaction === true;
  if (native) return <>
    <button type="button" disabled={!rewind} onClick={() => setOpen(true)} aria-label={t('chat:checkpoints.title')} title={t('chat:checkpoints.title')} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-overlay disabled:opacity-50"><MagnifyingGlassIcon className="h-4 w-4" /></button>
    <button type="button" disabled={!compaction} onClick={() => setCompactionOpen(true)} aria-label={t('chat:compaction.title')} title={t('chat:compaction.title')} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-overlay disabled:opacity-50"><ArrowsPointingInIcon className="h-4 w-4" /></button>
    {open && <Suspense fallback={null}><Checkpoints onClose={close} /></Suspense>}
    {compactionOpen && <Suspense fallback={null}><Compaction onClose={closeCompaction} /></Suspense>}
  </>;
  return <>
    <button type="button" onClick={() => setOpen(true)} aria-label={t('conversationTools.title', { defaultValue: 'Search conversations and bookmarks' })} title={t('conversationTools.title', { defaultValue: 'Search conversations and bookmarks' })} className="rounded-md p-1.5 text-text-secondary hover:bg-surface-overlay hover:text-text-primary"><MagnifyingGlassIcon className="h-4 w-4" /></button>
    {open && <Suspense fallback={null}><Panel onClose={close} /></Suspense>}
  </>;
}
